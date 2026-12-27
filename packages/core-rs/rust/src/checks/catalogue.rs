// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The catalogue of problem ids the ship checks emit: each id's check site in the game's source (for a designer
//! diagnostic, its spec row), its severity and whether it blocks finalize. Every id the checks emit is listed here (a test
//! keeps them in step). Errors block finalize except environment-void and void-faces-not-planar, whose error text leaves
//! isOk alone (OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1417-1418, 1104-1113).

use crate::checks::problem::Severity;
use crate::js::map::JsMap;
use crate::planned::Makers;
use std::sync::OnceLock;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

#[derive(Clone)]
pub struct ProblemIdInfo {
    /// The check site, as an official source citation; for a designer diagnostic, the spec row it comes from.
    pub source: String,
    /// The worst severity it is emitted at.
    pub severity: Severity,
    /// Every severity it is emitted at, when more than one (door-states-missing is a warning or a note); left out otherwise.
    pub severities: Option<Vec<Severity>>,
    pub blocks_finalize: bool,
}

/// Each id: its source, its worst severity, every severity when more than one, and whether it blocks finalize.
const IDS: &[(&str, &str, Severity, &[Severity], bool)] = &[
    ("name-blank", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:454-458", Severity::Error, &[], true),
    ("name-invalid", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:459-463", Severity::Error, &[], true),
    ("memory-size-exceeded", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:471-477", Severity::Error, &[], true),
    ("memory-size-high", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:479-484", Severity::Warning, &[], false),
    ("memory-size", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:485-489", Severity::Note, &[], false),
    ("compressed-size-exceeded", "OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:494-501", Severity::Error, &[], true),
    ("compressed-size-high", "OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:502-507", Severity::Warning, &[], false),
    ("compressed-size", "OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:508-513", Severity::Note, &[], false),
    ("no-hull", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:516-520", Severity::Error, &[], true),
    ("hull-too-big", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:521-525", Severity::Error, &[], true),
    ("no-maneuver-drive", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:527-531", Severity::Error, &[], true),
    ("no-power-plant", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:533-537", Severity::Error, &[], true),
    ("no-capacitor", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:539-543", Severity::Error, &[], true),
    ("no-fuel", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:545-549", Severity::Error, &[], true),
    ("no-life-support", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:551-555", Severity::Error, &[], true),
    ("life-support-inadequate", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:556-562", Severity::Error, &[], true),
    ("no-helm", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:564-568", Severity::Error, &[], true),
    ("starship-no-ftl", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:570-578", Severity::Error, &[], true),
    ("model-out-of-bounds-port", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:622-627", Severity::Error, &[], true),
    ("model-out-of-bounds-starboard", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:629-634", Severity::Error, &[], true),
    ("model-out-of-bounds-aft", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:636-641", Severity::Error, &[], true),
    ("model-out-of-bounds-forward", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:643-648", Severity::Error, &[], true),
    ("model-out-of-bounds-below", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:650-655", Severity::Error, &[], true),
    ("model-out-of-bounds-aloft", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:657-662", Severity::Error, &[], true),
    ("hull-out-of-bounds-port", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:667-672", Severity::Error, &[], true),
    ("cg-outside-port", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:673-678", Severity::Error, &[], true),
    ("hull-out-of-bounds-starboard", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:680-685", Severity::Error, &[], true),
    ("cg-outside-starboard", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:686-691", Severity::Error, &[], true),
    ("hull-out-of-bounds-aft", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:693-698", Severity::Error, &[], true),
    ("cg-outside-aft", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:699-704", Severity::Error, &[], true),
    ("hull-out-of-bounds-forward", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:706-711", Severity::Error, &[], true),
    ("cg-outside-forward", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:712-717", Severity::Error, &[], true),
    ("hull-out-of-bounds-below", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:719-724", Severity::Error, &[], true),
    ("cg-outside-below", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:725-730", Severity::Error, &[], true),
    ("hull-out-of-bounds-aloft", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:732-737", Severity::Error, &[], true),
    ("cg-outside-aloft", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:738-743", Severity::Error, &[], true),
    ("ground-spawn-all", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:757-766", Severity::Warning, &[], false),
    ("ground-spawn-sides", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:767-798", Severity::Warning, &[], false),
    ("vertical-acceleration-weak", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:799-806", Severity::Warning, &[], false),
    ("power-plant-inadequate", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:810-812", Severity::Warning, &[], false),
    ("capacitor-inadequate", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:814-816", Severity::Warning, &[], false),
    ("ftl-drive-inadequate", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:826-831", Severity::Error, &[], true),
    ("ftl-drive-barely-adequate", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:832-834", Severity::Warning, &[], false),
    ("ftl-capacitor-inadequate", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:836-841", Severity::Error, &[], true),
    ("multiple-wormhole-drives", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:849-854", Severity::Error, &[], true),
    ("multiple-warp-drives", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:856-861", Severity::Error, &[], true),
    ("engineer-needed", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:863-867", Severity::Warning, &[], false),
    ("turret-no-module", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:869-881", Severity::Error, &[], true),
    ("sensor-no-station", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:883-888", Severity::Error, &[], true),
    ("sensor-no-volume", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:889-891", Severity::Warning, &[], false),
    ("shield-no-station", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:893-898", Severity::Error, &[], true),
    ("shield-no-volume", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:899-901", Severity::Warning, &[], false),
    ("bay-needs-sensor", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:903-908", Severity::Error, &[], true),
    ("energy-bay-capacitor-inadequate", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:921-939", Severity::Error, &[], true),
    ("energy-bay-capacitor-once", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:921-939", Severity::Warning, &[], false),
    ("harvester-bay-capacitor-inadequate", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:946-968", Severity::Error, &[], true),
    ("harvester-bay-capacitor-once", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:946-968", Severity::Warning, &[], false),
    ("tractor-beam-capacitor-inadequate", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:970-982", Severity::Error, &[], true),
    ("weapon-bay-no-volume", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:988-993", Severity::Error, &[], true),
    ("no-captain-berth", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:999-1000", Severity::Warning, &[], false),
    ("no-officer-berth", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1002-1003", Severity::Warning, &[], false),
    ("crew-berths-short", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1005-1007", Severity::Warning, &[], false),
    ("troop-berths-short", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1009-1012", Severity::Warning, &[], false),
    ("too-many-command-stations", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1017-1021", Severity::Error, &[], true),
    ("too-many-transporters", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1022-1026", Severity::Error, &[], true),
    ("too-many-stations-of-type", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1037-1049", Severity::Error, &[], true),
    ("too-many-turrets", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1051-1056", Severity::Error, &[], true),
    ("void-faces-not-planar", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1104-1113", Severity::Error, &[], false),
    ("outside-hull", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1134-1157", Severity::Error, &[], true),
    ("lift-outside-hull-older-clients", "OpenShoresMain@6d747b4 src/lib/data/designs/auscreport.cpp:1150-1162", Severity::Warning, &[], false),
    ("lift-no-group", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1161-1165", Severity::Warning, &[], false),
    ("room-void-no-group", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1166-1170", Severity::Warning, &[], false),
    ("room-mesh-no-group", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1171-1175", Severity::Warning, &[], false),
    ("window-no-group", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1176-1180", Severity::Warning, &[], false),
    ("path-blocked-both-ends", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1193-1205", Severity::Error, &[], true),
    ("path-end-blocked", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1203-1230", Severity::Error, &[], true),
    ("loose-part-outside-hull", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1233-1259", Severity::Error, &[], true),
    ("mesh-outside-hull", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1260-1281", Severity::Error, &[], true),
    ("duplicate-berth-or-path", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1294-1301", Severity::Warning, &[], false),
    ("duplicate-part", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1302-1310", Severity::Error, &[], true),
    ("skipping-remainder-of-analysis", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1314-1315", Severity::Warning, &[], false),
    ("hull-separate", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1318-1409", Severity::Error, &[], true),
    ("no-hull-parts", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1410-1415", Severity::Error, &[], true),
    ("environment-void", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1417-1418", Severity::Error, &[], false),
    ("no-room-voids", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1427-1431", Severity::Error, &[], true),
    ("too-many-citizen-posts", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1433-1439", Severity::Error, &[], true),
    ("too-many-troop-posts", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1441-1450", Severity::Error, &[], true),
    ("too-many-livestock-posts", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1452-1458", Severity::Error, &[], true),
    ("livestock-posts-random", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1459-1461", Severity::Note, &[], false),
    ("lift-no-stops", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1474-1479", Severity::Error, &[], true),
    ("lift-stop-no-door", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1484-1504", Severity::Error, &[], true),
    ("door-no-open-state", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1524-1529", Severity::Warning, &[], false),
    ("door-open-no-room-void", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1546-1550", Severity::Warning, &[], false),
    ("hull-door-open-no-hull-void", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1552-1575", Severity::Warning, &[], false),
    ("lift-door-no-stop", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1579-1596", Severity::Error, &[], true),
    ("service-panel-unassociated", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1598-1613", Severity::Error, &[], true),
    ("associated-part-missing", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1636-1641", Severity::Error, &[], true),
    ("transporters-share-room", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1645-1652", Severity::Error, &[], true),
    ("no-paths", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1656-1657", Severity::Warning, &[], false),
    ("no-doors", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1659-1660", Severity::Warning, &[], false),
    ("no-hull-doors", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1662-1663", Severity::Warning, &[], false),
    ("skipping-detailed-analysis", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1666-1667", Severity::Warning, &[], false),
    ("success", "OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1669-1670", Severity::Note, &[], false),
    // Designer diagnostics (diagnostics-collision.ts): the spec row each comes from. None blocks finalize.
    ("void-past-wall", "spec §5.5b: Popping out of the interior: room void extends past its room's walls", Severity::Warning, &[], false),
    ("void-without-room", "spec §5.5b: Matching a room void to its room: a room void inside no Room part is a separate note", Severity::Note, &[], false),
    ("kit-unlit", "spec §5.5b: designer diagnostics: Mesh parts in a room's group with no Room part in it, drawn with the hull in the outside light (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:3347-3364, 3402-3407, 17650-17651, 17844-17845)", Severity::Note, &[], false),
    ("barrier-past-hull", "spec §5.5b: designer diagnostics: a barrier reaching past the Hull parts' box plus 2 ft, where the game doesn't test walking (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:4833-4842, 4890-4895, 4963-5023)", Severity::Note, &[], false),
    ("void-gap", "spec §5.5b: Popping out of the interior: gaps between voids along walk paths and through doorways", Severity::Warning, &[Severity::Warning, Severity::Note], false),
    ("void-not-closed", "spec §5.5b: Popping out of the interior: void not a closed shell", Severity::Warning, &[], false),
    ("void-not-planar", "spec §5.5b: Popping out of the interior: void not a planar shell", Severity::Warning, &[], false),
    ("void-state-only", "spec §5.5b: Popping out of the interior: void only exists in a door/gear state", Severity::Note, &[], false),
    // Designer diagnostics (diagnostics-pathing.ts): the spec row each comes from. None blocks finalize.
    ("room-uncovered", "spec §5.5b: Crew stuck in a room: room with no path node visible in a straight line from inside it (coverage sampling)", Severity::Warning, &[Severity::Warning, Severity::Note], false),
    ("room-node-dead-end", "spec §5.5b: Crew stuck in a room: a room whose nearest visible node is not connected to the main network", Severity::Warning, &[], false),
    ("room-coverage-unchecked", "spec §5.5b: (coverage limits): a room void with tilted artificial gravity (its floor isn't level) or past the 800 m size limit isn't sampled", Severity::Note, &[], false),
    ("room-no-crossing", "spec §5.5b: Crew stuck in a room: no path across the room linking its doors", Severity::Warning, &[], false),
    ("network-split", "spec §5.5b: Crew stuck in a room: path network split into disconnected pieces (from the main network: the hull exit's or the largest piece, or on a gear-less transporter ship the transporter's piece)", Severity::Warning, &[], false),
    ("path-through-solid", "spec §5.5b: Walking into walls: path segment crosses solid along its length (outside the stretches a void-gap covers)", Severity::Warning, &[], false),
    ("station-unreachable", "spec §5.5b: Never reaching their station: station, console or turret operator position with no visible reachable node (flight), unless the game seats its crew with none: a berth of the right kind whose occupant picks it as the closest free station and stands strictly under 4 ft from it in the station's frame, height left out (OpenShoresMain@063e763 src/lib/atom/entities/actors/danpc.cpp:3582-3601, 3375-3391, 3709-3726; OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:2187-2368), or a clear straight line from that berth (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:7655-7663, 7808-7820)", Severity::Warning, &[], false),
    ("berth-unreachable", "spec §5.5b: Never reaching their station: berth with no visible reachable node (flight), unless its occupant sits at a station from it or walks a clear straight line there (as for station-unreachable); the game places crew at their berth with no walking (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:6764-6774) and sends them back to it only when every station is taken (OpenShoresMain@063e763 src/lib/atom/entities/actors/danpc.cpp:3603-3643)", Severity::Warning, &[], false),
    ("post-unreachable", "spec §5.5b: Never reaching their station: post with no visible reachable node (flight)", Severity::Warning, &[], false),
    ("exit-unreachable", "spec §5.5b: Which game state the pathing checks assume: hull exits and external ladders reachable when landed (a design with landing gear)", Severity::Warning, &[], false),
    ("no-walk-exit", "spec §5.5b: Which game state the pathing checks assume: exits on a design with no landing gear, and no transporter", Severity::Note, &[], false),
    ("lift-stop-dropped", "spec §5.5b: Lost at lifts: lift stops the game would drop without a warning, with the reason", Severity::Warning, &[], false),
    ("path-near-miss", "spec §5.5b: (all): path ends that nearly meet but miss the 1e-5 ft tolerance", Severity::Note, &[], false),
    ("low-headroom", "spec §5.5b: (all): headroom along walk paths under 2 m, floor to ceiling of the room void (Drydock's figure, from the eyes of the game's default human; the game has no rule)", Severity::Note, &[], false),
    ("lift-no-backup", "spec §5.5b: Severity of designer diagnostics: a lift with no backup corridor", Severity::Note, &[], false),
    ("door-no-path", "spec §5.5b: Door wiring: a closable door with no walk-path segment through it, standing between two room voids, that the game doesn't already warn about", Severity::Warning, &[], false),
    ("door-unused", "spec §5.5b: Door wiring: any other closable door with no walk-path segment through it (not between two room voids, or already warned about by the game)", Severity::Note, &[], false),
    ("door-path-untied", "spec §5.5b: Door wiring: a path segment through a door that isn't tied to the door at all, so crew don't open it (a path tied to the door in any state carries its id and the walker opens it: OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:7668-7690, 7785-7787, 7807-7809; OpenShoresMain@5972fc2 src/lib/atom/entities/actors/dasentient.cpp:4273-4281)", Severity::Warning, &[], false),
    ("decor-door-blocks-path", "spec §5.5b: Door wiring: a walk or ladder path through a plain Decor (5) door, which NPCs never open: it is manual and never on a route step (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:7004-7006, 7786, 7808; OpenShoresMain@5972fc2 src/lib/data/designs/auscreporthelpers.cpp:75-78); or through a Decor Automatic (6) door that starts locked shut, which is not automatic while locked (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:7031; OpenShoresMain@5972fc2 src/lib/data/designs/auscreporthelpers.cpp:75-78, 90-104)", Severity::Warning, &[], false),
    ("hatch-crossed-open", "spec §5.5b: Door wiring: a walk path across a floor hatch tied to the hatch in a state other than Open, so crew open the hatch and walk over the hole (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:7785-7787, 7807-7809; OpenShoresMain@5972fc2 src/lib/atom/entities/actors/dasentient.cpp:4273-4281; OpenShoresMain@5972fc2 src/lib/data/designs/auscroute.cpp:90-97)", Severity::Warning, &[], false),
    ("door-path-end-in-door-void", "spec §5.5b: Door wiring: a path end through a door lies in a void tied to the door, where a path not tied to the door meets it or none leads on (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:8043-8069, OpenShoresMain@063e763 src/lib/atom/entities/actors/dasentient.cpp:4273-4291)", Severity::Warning, &[], false),
    ("door-switch-unreachable", "spec §5.5b: Door wiring: a door switch (operator location) that no walk-path node can reach", Severity::Warning, &[], false),
    ("hull-door-outside", "spec §5.5b: Door wiring: a hull door with no hull void tied to its Open state, or its outside path end unreachable while closed", Severity::Warning, &[], false),
    ("door-no-collision", "spec §5.5b: Door wiring: a door whose Closed state mesh doesn't block (no collision silhouette)", Severity::Warning, &[], false),
    ("ladder-points-down", "spec §5.5b: (all): a ladder path whose end 2 is lower than end 1; the game's climber goes from end 1 to end 2", Severity::Warning, &[], false),
    ("weightless-climb", "play: a walk path that climbs more than 5 ft inside weightless room voids: crew on a walk path only push themselves level (OpenShoresMain@5972fc2 src/lib/atom/entities/actors/daperson.cpp:14822-14830, OpenShoresMain@5972fc2 src/lib/atom/entities/actors/dasentient.cpp:4175-4193, OpenShoresMain@5972fc2 src/lib/data/designs/auscroute.cpp:41-49)", Severity::Warning, &[], false),
    // Play diagnostics (diagnostics-play.ts): things that pass Finalize but fail in play, each met on a ship that did. None blocks finalize.
    ("hold-no-access", "play: hold volume with no room void of Hold access (OpenShoresMain@5972fc2 src/lib/util/audef.h:413-426, OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:6310-6314, OpenShoresMain@5972fc2 src/lib/client/inventory/auaccesshold.cpp:224-290)", Severity::Note, &[], false),
    ("no-gravity", "play: life support without the gravity module, so people aboard have no weight out of an atmosphere (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:5620-5641)", Severity::Note, &[], false),
    ("room-named-hull", "play: a room void in the group \"Hull\", which the game leaves out of its list of rooms (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:7266-7279)", Severity::Note, &[], false),
    ("transporter-not-working", "play: a transporter station without a transporter module, without pads, or with no sensor range (OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.cpp:2084-2095, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16731-16737, OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/davessel.h:4825)", Severity::Note, &[], false),
    ("transporter-pad-no-room", "play: a transporter pad with no room over it: whoever arrives is put there untested, in the hull or outside the ship (OpenShoresMain@063e763 src/lib/atom/entities/units/dacapsule.cpp:422-431, OpenShoresMain@063e763 src/lib/atom/entities/base/dateleporter.cpp:465-474, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:8409-8424)", Severity::Warning, &[], false),
    ("laid-on-edge", "play: a berth, post, console, parking spot or launcher on edge with its middle on the floor, so what the game puts there by the part's own axes is tipped over and half under it (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:17308-17349, 18391-18403, 18820-18829, 19460-19471, 19551-19563)", Severity::Warning, &[], false),
    ("warp-not-sustained", "play: a warp drive the power plant or capacitor cannot keep firing (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:4258-4347, OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:4591-4616; a solar array makes no power while an FTL drive is hot, OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:3924-3934, 3992-4002)", Severity::Note, &[], false),
    ("ramp-boarding-snap", "play: walking in along the ground, the first point inside the ship has its floor off the ground, and the game moves the feet to it in one step (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:1755-1812; OpenShoresMain@5972fc2 src/lib/atom/entities/base/daatom.cpp:621-647, 3298-3362)", Severity::Note, &[], false),
    ("ramp-boarding-air", "play: a step out of one of a hull door's hull voids, or along the hull across its ramp, joins the ship in no room void, where the game finds no floor (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:5097-5117; OpenShoresMain@5972fc2 src/lib/atom/core/auqueryenvironment.h:170)", Severity::Note, &[], false),
    ("ramp-side-step", "play: on a hull door's ramp, a side step leaves the room voids tied to its Open state while still in the hull's collision shape, where the game keeps the person aboard and finds no floor (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:4958-5086, 5125-5143; OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:1725-1753, 5097-5117; OpenShoresMain@5972fc2 src/lib/atom/core/auqueryenvironment.h:170); a warning, as a person gets stuck there in play", Severity::Warning, &[], false),
    ("door-shut-void-passes", "play: a void tied to a door's Closed state reaches into the shut door, and the game tests no solid but a barrier at a step inside an active void, so a walk goes through the shut door (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5049-5082, 23312-23339, 11585-11609)", Severity::Note, &[], false),
    ("door-state-empty", "play: a door stores one of states 0-10 with no faces, which the game counts as there and draws as nothing; a warning when Closed is, as the shut door can't be seen, and a note for the others, as the game's designer leaves Open empty and an empty state on the way shows the one before it (OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:11521-11533, 11850-11861; OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:13768-13784)", Severity::Warning, &[Severity::Warning, Severity::Note], false),
    ("door-states-missing", "play: a door stores Closed and Open and not every state between; the client steps through stored states only, so a door with some missing moves in bigger steps and one with none between snaps (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:17553-17581, 13768-13784)", Severity::Note, &[], false),
    ("door-leaf-outside-wall", "play: a door whose Open state is its Closed leaf moved in its own plane, with no wall face on both sides of the open leaf at the wall's depth; only the Closed mesh collides and every state is drawn as stored (OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:11550-11558, 11850-11861)", Severity::Note, &[], false),
    ("door-leaf-hits", "play: a door's leaf in one of states 1-10 crosses a wall, a station or console, another door or another door's doorway void; only the Closed mesh collides and every state is drawn as stored (OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:11550-11558, 11850-11861)", Severity::Warning, &[Severity::Warning, Severity::Note], false),
    ("door-wall-uncut", "play: a door with a room void tied to its Open state whose way across meets a Room or Hull face before the room in front, so its doorway void and path run through uncut wall (the game asks a door for that void, OpenShoresMain@ae5f268 src/lib/data/designs/auscreport.cpp:1546-1550)", Severity::Warning, &[], false),
    ("door-narrow", "play: a door narrower than its play-tested size (40 in for a hatch, 38 in for an interior door) by more than 0.5 in, or lower than 2 m (Drydock's minimum)", Severity::Note, &[], false),
    ("door-switch-unset", "play: a door with both switches unset, which the game puts at the Closed mesh's center (OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:11820-11847)", Severity::Note, &[], false),
    ("door-switch-origin", "play: a door with one switch unset, which the game leaves at the ship's origin, and the automatic close measures from it (OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:11820-11847; OpenShoresMain@ae5f268 src/lib/atom/entities/vehicles/dasc.cpp:12088-12100)", Severity::Warning, &[], false),
    ("door-switch-far", "play: an automatic door with both switches more than 2 m from the straight way through it, which it opens by (OpenShoresMain@063e763 src/lib/data/designs/auscreporthelpers.cpp:724-750, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:7421-7434)", Severity::Warning, &[], false),
    ("hull-door-not-boardable", "play: a hull door open to the ground with no tied boarding room void, or no switch reachable from the ground (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:1725-1812, 6866, 4905, 4927)", Severity::Note, &[], false),
    ("no-mission-status", "play: no Mission Status display, no console and no Command Station, so only the pilot sees the ETE (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:15196, 2988-3003; OpenShoresMain@5972fc2 src/lib/atom/parts/dpconsole.cpp:440-469; the command chair sidebar; OpenShoresMain@5972fc2 src/lib/data/designs/austation.h:141-146; OpenShoresMain@5972fc2 src/lib/atom/entities/actors/daperson.cpp:3158-3166)", Severity::Note, &[], false),
    ("turret-view-turned", "play: a turret with a Gun shape (a turret all in its Base shape, as a decor figure is, gets none) whose gunner's up (-firing direction × gun axis, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21401-21422) points against its base axis, as the game's Symmetrical Copy leaves a mirrored turret (OpenShoresMain@063e763 src/lib/data/designs/audesign.cpp:1399-1431, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:20895-20910); a crew gunner's base turn worked out around that up and applied about the base axis, so it turns away from the target (OpenShoresMain@063e763 src/lib/atom/entities/actors/dasentient.cpp:4744-4789, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21383-21389 and 21424-21443). From the source, not yet tried in the game", Severity::Note, &[], false),
    ("doorway-low", "play: a door whose doorway's head hangs lower than the picture of the game's default human reaches as they walk, 0.87 ft over level eyes: a near plane half as far off as the client sets it, as its matrix halves it (OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:3388-3395, 3567-3573, OpenShoresMain@063e763 src/lib/math/aumatrix4x4.h:774-802)", Severity::Note, &[], false),
    // Landing gear (diagnostics_gear.rs): the last three take the companion, so checkDesign never gives them.
    ("gear-below-hull", "play: a part that hangs lower than the landed gear; a landed ship rests on the lowest point of its hull and gear alone (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:7373-7387, 12750-12765)", Severity::Warning, &[], false),
    ("gear-uneven", "play: a landed leg that ends more than 3 in above the longest one (Drydock's figure); the ship rests on its lowest point and stays level (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:7373-7387)", Severity::Warning, &[], false),
    ("gear-flying-apart", "play: gear whose flying pose touches no hull, by the game's own test, which it makes of the stored pose alone (OpenShoresMain@063e763 src/lib/data/designs/auscreport.cpp:1332-1424, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:12703-12714)", Severity::Warning, &[], false),
    ("gear-through-hull", "play: gear that is drawn through the hull or a room in a step between, where neither pose touches it; every state is drawn as stored (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:17610-17660)", Severity::Note, &[], false),
    ("gear-blocks-way", "play: landed gear in every way on from a hull door or an outside ladder; gear blocks by its outline from three sides, grown by 2 ft (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:12606-12613)", Severity::Warning, &[], false),
    ("gear-covers-opening", "play: flying gear less than 3 ft before half of a window or a hull door or more (Drydock's figures)", Severity::Warning, &[], false),
    ("gear-refused", "play: gear stored Retracted that touches the hull only when Extended; Finalize tests the stored pose (OpenShoresMain@063e763 src/lib/data/designs/auscreport.cpp:1332-1424, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:12703-12714)", Severity::Warning, &[], false),
    ("gear-no-obstruction", "play: gear with faces in a pose and no collision shape for it, which Finalize makes only when a stored one isn't valid (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:12615-12628)", Severity::Warning, &[], false),
    ("gear-out", "drydock: landing gear with pieces or a step taken out as Mesh parts, which Drydock's Finalize refuses (gearProblems, by the notes Drydock keeps)", Severity::Error, &[], true),
    ("gear-pieces-cross", "play: two pieces of one landing gear that go through each other where the poses don't join them (gearProblems, by the notes Drydock keeps)", Severity::Note, &[], false),
    ("gear-step-old", "play: a step the user modeled that is further off the gear's motion than the steps beside it, and 1 ft (gearProblems, by the notes Drydock keeps)", Severity::Note, &[], false),
    // Turrets (diagnostics_turret.rs).
    ("turret-piece-out", "play: a turret whose Base or Gun state is there without faces, as Take Out leaves it; the game draws none and still fires (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21299-21309)", Severity::Warning, &[], false),
    ("turret-no-screen", "play: a turret without a gunner screen, which gives no station to sit at (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21320-21324); a note for one without a Gun state, which may be decor", Severity::Warning, &[Severity::Warning, Severity::Note], false),
    ("turret-shots-unknown", "play: a turret whose axes or firing direction are zero or run along each other, so that the muzzle's frame is made of nothing (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21445-21466)", Severity::Warning, &[], false),
    ("turret-unused-frames", "play: firing or reloading frames, which a ship never shows: its turrets are always in the state Gun (OpenShoresMain@063e763 src/lib/atom/core/auschelpers.cpp:315-318, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:14008-14031)", Severity::Note, &[], false),
    ("hull-unstreamlined", "play: a Starship or Spaceship below Atmospheric streamlining, a warning when it has landing gear or a hull door that opens to the ground and a note otherwise; half the drag of an Atmospheric hull (OpenShoresMain@063e763 src/lib/data/designs/auscreport.cpp:4359-4370, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:8237-8255), 1/50 of its hits lost every second in water instead of every minute (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:15832-15890), and air denser than .95 takes a tenth of its structural hits every second (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:11612-11636, OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:857-863), which gas giants and a few worlds nobody can live on have (OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldgasgiant.cpp:501, OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldglobe.cpp:2291-2381)", Severity::Warning, &[Severity::Warning, Severity::Note], false),
    ("piece-inside-out", "play: a closed piece of a Hull part (a warning) or a Mesh part (a note) whose faces look inward, and that isn't the inner side of a hollow or a room's lining (Drydock's test); the game draws a face only from the side its corners go clockwise on (OpenShoresMain@063e763 src/lib/designer/core/audesignerview.cpp:3282-3284)", Severity::Warning, &[Severity::Warning, Severity::Note], false),
    // Texture diagnostics (textures.ts): the spec row each comes from, and the game source it rests on. None blocks finalize.
    ("face-empty-slot", "spec §5.7: a face using an empty slot (slot 15, or a slot with no image and an unknown library id: OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.f.glsl:72-73, OpenShoresMain@5972fc2 src/lib/graphics/augleffects.cpp:822-823)", Severity::Note, &[], false),
    ("texture-library-unknown", "spec §5.7: a library id the game doesn't know (OpenShoresMain@5972fc2 src/lib/graphics/autexturelib.h:13-145, OpenShoresMain@5972fc2 src/lib/graphics/augleffects.cpp:822-823)", Severity::Warning, &[], false),
    ("image-over-designer-limit", "spec §5.7: image-over-designer-limit, an image over 2048 px (MaxImageDimension; 256 before 1c4a45c), which the game scales down to fit 2048 px when it opens or finalizes the design and on a palette edit (OpenShoresMain@1c4a45c src/lib/data/designs/audesign.cpp:46-79, OpenShoresMain@1c4a45c src/lib/data/designs/auscdesign.cpp:2819, OpenShoresMain@1c4a45c src/lib/client/core/auapp.cpp:5373-5376, OpenShoresMain@1c4a45c src/lib/atom/core/auatominterface.cpp:1190-1196)", Severity::Note, &[], false),
    ("image-over-write-limit", "spec §5.7: an image over our write limit (IMAGE_WRITE_LIMIT_PX, 2048, the game's own MaxImageDimension: OpenShoresMain@1c4a45c src/lib/data/designs/audesign.cpp:56-59)", Severity::Warning, &[], false),
    ("image-undecodable", "spec §5.7: a palette image Drydock can't decode (geometry/png.ts)", Severity::Note, &[], false),
    ("effect-unknown", "spec §5.7: an out-of-range effect number (OpenShoresMain@5972fc2 src/lib/math/auscface.h:32-67, OpenShoresMain@5972fc2 src/lib/graphics/augleffects.cpp:771-809)", Severity::Warning, &[], false),
    ("texture-state-unreadable", "spec §5.7: the texture checks never throw on a design that loads; a state part whose body doesn't decode is skipped with this note", Severity::Note, &[], false),
    ("compressed-size-near-limit", "spec §5.7: the compressed size within 1% below the limit it is shown against: the game re-writes custom images with Qt's PNG writer and door, gear, lift and turret states in its own order when it opens a file (OpenShoresMain@1c4a45c src/lib/data/designs/audesign.h:61-73, OpenShoresMain@1c4a45c src/lib/data/designs/auscparts.cpp:10272-10283), so its figure can sit a little above Drydock's", Severity::Warning, &[], false),
    // Drydock's own rule (volumes.rs).
    ("volumes-over-hull", "drydock: the volumes add up to no more than the hull volume measured now, as the sliders of the game's Spacecraft Design Properties dialog have it (OpenShoresMain@1c4a45c src/lib/designer/spacecraft/workflow/auscdesignprops.cpp:1064-1434); Drydock's Finalize refuses a design over it", Severity::Error, &[], true),
    // Shape diagnostics (diagnostics-shape.ts): what the game does with the geometry. Notes only; none blocks finalize.
    ("normal-against-facing", "shape: a corner normal pointing away from its triangle's side, lit from behind (facing: OpenShoresMain@5972fc2 src/lib/math/auscface.h:797-821; culling: OpenShoresMain@5972fc2 src/lib/designer/core/audesignerview.cpp:3299-3301, OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:17757-17759; light: OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/H_SunLight.glsl:218-246, 285-298, 371; suns off in rooms: OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:13208-13216)", Severity::Note, &[], false),
    ("inconsistent-winding", "shape: two visible faces sharing a manifold edge wound in opposite directions (backface culling: OpenShoresMain@063e763 src/lib/designer/core/audesignerview.cpp:3282-3284)", Severity::Note, &[], false),
    ("normals-stale", "shape: a stored corner normal far from the one its surface gives, which the client lights by (stored normal: OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.v.glsl:22, 53; per corner, the default: OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.v.glsl:62-64; per pixel, when the client setting is on: OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.v.glsl:55-61, OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.f.glsl:85-87; the setting, off by default: OpenShoresMain@5972fc2 src/app/clients/scene/main.cpp:95; light: OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/H_SunLight.glsl:218-246, 285-298, 371; Drydock's 25° threshold)", Severity::Note, &[], false),
    ("degenerate-faces", "shape: collapsed faces, kept on load and dropped on the next rebuild, colliding until then (OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:487-500, 3805-3825, 3894-3910; OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:21-75)", Severity::Note, &[], false),
    ("hull-t-junctions", "shape: a hull corner lying on another face's edge (Drydock's test; the game source has none)", Severity::Note, &[], false),
    ("sliver-faces", "shape: a triangle under 0.01 ft at its narrowest (Drydock's threshold; facing from the corners, OpenShoresMain@5972fc2 src/lib/math/auscface.h:797-805; Smooth Vertices, OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:4808-4882; kept until exactly in a line, OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:487-500)", Severity::Note, &[], false),
    ("void-shell-open", "shape: a vertical line crossing a void's faces an odd number of times, three or more, which the straight-down parity test misreads (OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:3995-4019; OpenShoresMain@5972fc2 src/lib/math/aupoint.h:1952-1961)", Severity::Note, &[], false),
    ("ragged-seam", "shape: a crisp line whose points go to and fro about it in teeth of about one size (Drydock's test; the game source has none)", Severity::Note, &[], false),
    ("thin-wedges", "shape: long narrow triangles side by side with a jump in the light over both of their long sides, in a part that is otherwise lit smooth (Drydock's test; the game source has none)", Severity::Note, &[], false),
    ("flat-bands", "shape: rows of edges with a small bend that are lit flat, in a part that is otherwise lit smooth (Drydock's test; the game source has none)", Severity::Note, &[], false),
    ("light-breaks", "shape: an edge with next to no bend whose stored normals differ by more than that, in a part that is otherwise lit smooth (Drydock's test; the game source has none)", Severity::Note, &[], false),
    ("triangle-budget", "shape: the triangle count and the memory left (OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:351-354; OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:2374-2379)", Severity::Note, &[], false),
];

/// The catalogue, by id.
pub fn problem_ids() -> &'static JsMap<String, ProblemIdInfo> {
    static ALL: OnceLock<JsMap<String, ProblemIdInfo>> = OnceLock::new();
    ALL.get_or_init(|| {
        let info = |&(id, source, severity, all, blocks_finalize): &(&str, &str, Severity, &[Severity], bool)| {
            (id.to_owned(), ProblemIdInfo { source: source.to_owned(), severity, severities: (!all.is_empty()).then(|| all.to_vec()), blocks_finalize })
        };
        IDS.iter().map(info).collect()
    })
}

/// The repair that fixes each problem id, by repair id (build/repairs.ts runs them; checkDesign sets each problem's `repair` from this).
pub mod repair_for {
    pub const PATH_NEAR_MISS: &str = "snap-path-ends";
    pub const DOOR_PATH_UNTIED: &str = "tie-path-to-door";
    pub const VOID_PAST_WALL: &str = "shrink-void-inside-room";
    pub const VOID_NOT_CLOSED: &str = "close-void-shell";
    pub const NETWORK_SPLIT: &str = "join-network";
    pub const TURRET_VIEW_TURNED: &str = "turn-turret-view";
    pub const GEAR_REFUSED: &str = "store-gear-landed";
    pub const GEAR_NO_OBSTRUCTION: &str = "make-gear-solid";
    pub const HULL_UNSTREAMLINED: &str = "streamline-hull";
    pub const PIECE_INSIDE_OUT: &str = "turn-piece-outward";
    pub const TURRET_UNUSED_FRAMES: &str = "clear-turret-frames";
    pub const LAID_ON_EDGE: &str = "lay-flat";
    pub const ROOM_VOID_NO_GROUP: &str = "name-room";

    /// All of them by the name they have in the TypeScript core.
    pub const ALL: &[(&str, &str)] = &[("path-near-miss", PATH_NEAR_MISS), ("door-path-untied", DOOR_PATH_UNTIED), ("void-past-wall", VOID_PAST_WALL), ("void-not-closed", VOID_NOT_CLOSED), ("network-split", NETWORK_SPLIT), ("turret-view-turned", TURRET_VIEW_TURNED), ("gear-refused", GEAR_REFUSED), ("gear-no-obstruction", GEAR_NO_OBSTRUCTION), ("hull-unstreamlined", HULL_UNSTREAMLINED), ("piece-inside-out", PIECE_INSIDE_OUT), ("turret-unused-frames", TURRET_UNUSED_FRAMES), ("laid-on-edge", LAID_ON_EDGE), ("room-void-no-group", ROOM_VOID_NO_GROUP)];
}

/// The repair of a problem id, by its repair id.
pub fn repair_of(id: &str) -> Option<&'static str> {
    repair_for::ALL.iter().find(|(p, _)| *p == id).map(|(_, r)| *r)
}
