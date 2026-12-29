// SPDX-License-Identifier: MIT
// The api's constants, tables and texts. They stay TypeScript, so a page can read them before any module is loaded; one
// test compares them with Rust's (SWITCH.md).
import { freeze, standsForEmpty } from './plain';
import type { Companion, CrewJob, DesignModuleSlot, DesignState, EditOp, FitOptions, ParamSchema, PropPartType, ReferenceView, ReportSection, TurretPiece } from './types/api';
import type { ATLAS_DEFAULTS as CORE_ATLAS_DEFAULTS, PLANNER_DEFAULTS as CORE_PLANNER_DEFAULTS } from './types/api/texture-specs';
import type { InteriorCheckInfo } from './types/interior';
import type { QuadSize } from './types/build/clearances';
import type { Look, LookName as CoreLookName } from './types/knowledge/textures';
import type { ViewName as CoreViewName } from './types/render/cameras';
import type { EffectClock } from './types/render/effect-clock';
import type { ScreenLayoutName as CoreScreenLayoutName } from './types/texture/screens/layouts';

/**
 * The most triangles one list of faces as shapes may build, and one call in all (applyEdits, commandOfEdits, or
 * everything run inside withShapeBudget): Drydock's safety limit, 10,212,765 triangles, ten times what the game can hold
 * (checks/triangle-budget.ts); the game's own limit is held only at Finalize and library save. Each shape is capped (MAX_SEGMENTS and
 * the rest), and this caps how many a list or a call may build, so a short request can't exhaust the process's memory.
 * The builders that multiply their input (array, mesh, loft's strips, placeKit, splitLengthwise) refuse past it too,
 * counting from their arguments before they build anything.
 */
export const MAX_SHAPE_TRIANGLES: number = 10212765;

/** The names of every edit, each an edit builder of the same name. */
export const EDIT_OPS: readonly EditOp[] = freeze([
  'addPart',
  'deletePart',
  'duplicatePart',
  'duplicateLinked',
  'transformParts',
  'transformDesign',
  'moveTurretPiece',
  'setPartSettings',
  'setPartState',
  'setPartFlags',
  'setPathEnds',
  'setOperatorPlace',
  'setFaceAttributes',
  'replaceGeometry',
  'smoothParts',
  'flattenParts',
  'projectPartUV',
  'importMesh',
  'setDesignProperties',
  'setPaletteSlot',
  'addTexture',
  'renameTexture',
  'setTextureKind',
  'applyTexture',
  'packPalette',
  'clearSlots',
  'moveSlot',
  'mergeSlots',
  'freeSlot',
  'pinSlot',
  'replaceTextureImage',
  'startStack',
  'addLayer',
  'setLayer',
  'removeLayer',
  'moveLayer',
  'resizeStack',
  'setLayerImage',
  'commitTexture',
  'commitTextures',
  'unwrap',
  'markSeams',
  'seamsFromAngle',
  'clearPendingSeams',
  'pinUVs',
  'packIslands',
  'stitchUVs',
  'weldUVs',
  'flipUVs',
  'alignUVs',
  'snapUVsToTexel',
  'projectUV',
  'stripUV',
  'setDetail',
  'setOverlay',
  'setOwnTexels',
  'atlasTextures',
  'makeDoorFromPart',
  'makeWindowFromPart',
  'setCanopyWindow',
  'wrapHull',
  'makeDoor',
  'addDoor',
  'addLandingGear',
  'addPartOfType',
  'addScreenPlate',
  'addRoom',
  'addBarrierBox',
  'generateRoomVoid',
  'editRoom',
  'deleteRoom',
  'addLift',
  'setLiftStops',
  'addDoorBetween',
  'addBoardingRamp',
  'addRampPath',
  'addWindow',
  'addWindscreen',
  'generateWalkPaths',
  'repair',
  'placeKit',
  'placeProps',
  'revertPropOverrides',
  'updateProps',
  'duplicatePlacedProps',
  'pasteParts',
  'scaleShip',
  'setVolumes',
  'fitVolumes',
  'setModule',
  'setPartModule',
  'setStationPads',
  'setFiringPoint',
  'autoUV',
  'transformUV',
  'splitLengthwise',
  'setUVs',
  'atlasUV',
  'setEffectUV',
  'applyLook',
  'setFinish',
  'setCornerGlow',
  'setEffectIntensity',
  'tieToSystem',
  'addSectionLoft',
  'addForm',
  'setForm',
  'redraw',
  'setStandsOn',
  'setBothSides',
  'addBody',
  'setPrimitive',
  'convertToForm',
  'setPoints',
  'setLines',
  'setAreas',
  'setBody',
  'setCutter',
  'slicePart',
  'cutPart',
  'addPlates',
  'loopCut',
  'pushPull',
  'inset',
  'subdivideParts',
  'bevelEdges',
  'filletParts',
  'symmetrizePart',
  'arrayPart',
  'bridge',
  'deformPart',
  'decimateParts',
  'shellPart',
  'moveElements',
  'mergePoints',
  'mergeByDistance',
  'dissolve',
  'deleteElements',
  'extrudeEdges',
  'joinFaces',
  'joinFlatFaces',
  'slideElements',
  'knifeCut',
  'conformToSurface',
  'joinParts',
  'separateParts',
  'withSymmetry',
  'withLinked',
  'makeRoom',
  'reshapeRoom',
  'setRoom',
  'removeRoom',
  'letDrydockKeep',
  'setRoomEdge',
  'setPlayers',
  'refitWalked',
  'fitRoomToWalked',
  'regenerateInnerWalls',
  'detachRoomPart',
  'setPartRoom',
  'syncRoomGroups',
  'moveRooms',
  'resizeRoom',
  'moveWalls',
  'scaleRoom',
  'splitRoom',
  'mergeRooms',
  'pairRooms',
  'unpairRooms',
  'keepInside',
  'adoptRoom',
  'addCorridor',
  'editCorridor',
  'findAnotherWay',
  'layBarrierFloor',
  'addRoomLink',
  'setRoomLink',
  'removeRoomLink',
  'closeGap',
  'addLiftLink',
  'setLiftLink',
  'addSteps',
  'markEntrance',
  'unmarkEntrance',
  'addEntrance',
  'addUse',
  'attachUse',
  'berthHere',
  'setSolid',
  'keepAboard',
  'layCrewPaths',
  'keepCrewPaths',
  'shadeFaces',
  'markEdges',
  'pullRoom',
  'roomToBody',
  'duplicateRooms',
  'arrayRooms',
  'unlinkRooms',
  'groupRooms',
  'groupParts',
  'setGroup',
  'ungroup',
  'makeGear',
  'setGearMotion',
  'takeOutGear',
  'putBackGear',
  'setGearStep',
  'mirrorGear',
  'makeTurret',
  'setTurretPoints',
  'setTurretGunner',
  'takeOutTurretPiece',
  'useAsTurretPiece',
  'clearTurretFrames',
  'placeOn',
  'arrayContents',
  'mirrorContents',
  'alignContents',
  'spaceContents',
  'saveRoom',
  'placeRoom',
  'setPropFoot',
  'bakeRoomLight',
  'clearBakedLight',
  'applyDimFixes',
  'removeDimFix',
  'setTrimSheet',
  'mapToStrip',
  'snapToStrip',
  'setTrimBands',
  'refitStrip',
  'mapToBest',
  'mirrorTwin',
  'addScreen',
  'setScreenStyle',
  'setDesignColors',
  'addMark',
  'setMark',
  'placeDecal',
  'copyToDecal',
  'makeLens',
  'addPanelLines',
  'editPanelLines',
  'changePartType',
  'extractFaceToPart',
  'setPartGroup',
]);

/**
 * The exports that stay with the host: a sandbox is not given these. All but sharedBufferViews, trimUse, bodyView and bodyFaces are not plain data;
 * the first is a host's check on what it posts, and the others answer a page in typed arrays, neither of use to a script.
 */
export const HOST_ONLY: readonly string[] = freeze([
  'CheckClient',
  'CheckHost',
  'CheckServer',
  'DesignDocument',
  'PointLookup',
  'commandOf',
  'commandOfCompanionEdit',
  'commandOfEdits',
  'commandWithCompanion',
  'imageBudget',
  'sharedBufferViews',
  'withShapeBudget',
  'commitSheets',
  'pixelDelta',
  'applyPixels',
  'readLayerFiles',
  'layerPng',
  'olderSheets',
  'tilesToPack',
  'settleHullVolume',
  'finalizeCopy',
  'fitWalkedSteps',
  'bakeRoomLightSteps',
  'keepFit',
  'turretSweepSteps',
  'trimUse',
  'bodyView',
  'bodyFaces',
]);

/** The four TurretPiece names, in order. */
export const TURRET_PIECES: readonly TurretPiece[] = freeze(['base', 'gun', 'screen', 'gunner']);

/** The largest model file importMesh and previewImport read: 64 MiB, checked before anything is parsed. */
export const MAX_FILE_BYTES: number = 67108864;

/**
 * The tEXt keyword a library thumbnail carries its design file's SHA-256 under (64 lower-case hex digits). The library
 * hook reads it to tell which file a picture was made from (drydock-library-hook packages/library-hook/src/pngstamp.h,
 * kSohHashKey).
 */
export const LIBRARY_HASH_KEY = "drydock-soh-sha256";

/**
 * The default standing eye height in feet, 1.68 m: the Eye Height the game's character screen shows for its default
 * character (OpenShoresMain@ae5f268 src/lib/client/player/auintrobase.cpp:2205). Stand here and the walk use it until
 * the user sets another in Preferences.
 */
export const DEFAULT_EYE_FT: number = 5.511811023622046;

/** Slots 0 and 1 (the hull material), pinned by default. */
export const DEFAULT_PINS: readonly number[] = freeze([0, 1]);

/** The most paint layer files a host reads for one design, one after another. */
export const MAX_LAYER_FILES = 512;

/** The most bytes of paint layer files a host reads for one design. */
export const MAX_LAYER_FILE_BYTES: number = 1073741824;

/** Detail weights: High 2, Normal 1, Low 0.5, a linear scale on an island's px per foot. */
export const DETAIL_WEIGHT: Readonly<{
    high: 2;
    normal: 1;
    low: 0.5;
}> = freeze({ high: 2, normal: 1, low: 0.5 });

/** Auto density's boarding distance: the hull's own sheets aim at one texel a screen pixel from 50 ft. */
export const BOARDING_FT = 50;

/** The mean stretch an island may have and still count as even (0.1): the bound Unwrap's flat charts are held to. */
export const FLAT_MEAN_STRETCH = 0.1;

/** Auto density's view height in px: 1080. */
export const AUTO_VIEW_PX = 1080;

/** Auto density's vertical view angle in degrees: 50, the app's FOV_DEG. */
export const AUTO_VIEW_FOV_DEG = 50;

/**
 * The edits able to move or remove an existing part's points: each carries the overlay parts over the hull it moves
 * in the same step (Decal parts, parts marked with setOverlay, and Mesh parts lying just over the hull), each corner
 * at its height over the same spot of the hull. Every other edit is in NO_HULL_SHAPE_OPS.
 */
export const HULL_SHAPE_OPS: readonly EditOp[] = freeze([
  'deletePart',
  'transformParts',
  'replaceGeometry',
  'smoothParts',
  'flattenParts',
  'makeDoorFromPart',
  'makeWindowFromPart',
  'setCanopyWindow',
  'makeDoor',
  'addDoorBetween',
  'editRoom',
  'deleteRoom',
  'addWindow',
  'addWindscreen',
  'updateProps',
  'revertPropOverrides',
  'scaleShip',
  'splitLengthwise',
  'slicePart',
  'cutPart',
  'addPlates',
  'loopCut',
  'pushPull',
  'inset',
  'subdivideParts',
  'bevelEdges',
  'filletParts',
  'symmetrizePart',
  'bridge',
  'deformPart',
  'decimateParts',
  'shellPart',
  'moveElements',
  'slideElements',
  'conformToSurface',
  'mergePoints',
  'mergeByDistance',
  'dissolve',
  'deleteElements',
  'extrudeEdges',
  'joinParts',
  'separateParts',
  'withSymmetry',
  'withLinked',
  'addSectionLoft',
  'setForm',
  'redraw',
  'setPrimitive',
  'convertToForm',
  'setPoints',
  'setLines',
  'setAreas',
  'setCutter',
  'transformDesign',
  'moveTurretPiece',
  'reshapeRoom',
  'removeRoom',
  'regenerateInnerWalls',
  'setPartRoom',
  'syncRoomGroups',
  'pullRoom',
  'roomToBody',
  'duplicateRooms',
  'arrayRooms',
  'moveRooms',
  'resizeRoom',
  'moveWalls',
  'scaleRoom',
  'addCorridor',
  'editCorridor',
  'findAnotherWay',
  'addRoomLink',
  'setRoomLink',
  'removeRoomLink',
  'closeGap',
  'addLiftLink',
  'setLiftLink',
  'addSteps',
  'addEntrance',
  'makeGear',
  'putBackGear',
  'makeTurret',
  'useAsTurretPiece',
  'placeOn',
  'mirrorContents',
  'alignContents',
  'spaceContents',
  'changePartType',
  'extractFaceToPart',
]);

/** Every edit not in HULL_SHAPE_OPS: none moves or removes an existing part's points but transformDesign, which moves the overlays with the hull. */
export const NO_HULL_SHAPE_OPS: readonly EditOp[] = freeze([
  'addPart',
  'duplicatePart',
  'duplicateLinked',
  'setPartSettings',
  'setPartState',
  'setPartFlags',
  'setPartGroup',
  'setPathEnds',
  'setOperatorPlace',
  'setFaceAttributes',
  'projectPartUV',
  'importMesh',
  'setDesignProperties',
  'setVolumes',
  'fitVolumes',
  'setModule',
  'setPartModule',
  'setStationPads',
  'setFiringPoint',
  'setPaletteSlot',
  'addTexture',
  'renameTexture',
  'setTextureKind',
  'applyTexture',
  'packPalette',
  'clearSlots',
  'moveSlot',
  'mergeSlots',
  'freeSlot',
  'pinSlot',
  'replaceTextureImage',
  'unwrap',
  'markSeams',
  'seamsFromAngle',
  'clearPendingSeams',
  'pinUVs',
  'packIslands',
  'stitchUVs',
  'weldUVs',
  'flipUVs',
  'alignUVs',
  'snapUVsToTexel',
  'projectUV',
  'stripUV',
  'setDetail',
  'setOwnTexels',
  'startStack',
  'addLayer',
  'setLayer',
  'removeLayer',
  'moveLayer',
  'resizeStack',
  'setLayerImage',
  'commitTexture',
  'commitTextures',
  'atlasTextures',
  'addDoor',
  'addLandingGear',
  'addPartOfType',
  'addForm',
  'setStandsOn',
  'setBothSides',
  'addBody',
  'setBody',
  'addScreenPlate',
  'addRoom',
  'addBarrierBox',
  'generateRoomVoid',
  'addLift',
  'setLiftStops',
  'addRampPath',
  'generateWalkPaths',
  'placeKit',
  'placeProps',
  'duplicatePlacedProps',
  'pasteParts',
  'autoUV',
  'transformUV',
  'setUVs',
  'atlasUV',
  'setEffectUV',
  'applyLook',
  'setFinish',
  'setCornerGlow',
  'setEffectIntensity',
  'tieToSystem',
  'arrayPart',
  'setOverlay',
  'repair',
  'addBoardingRamp',
  'makeRoom',
  'setRoom',
  'letDrydockKeep',
  'setRoomEdge',
  'refitWalked',
  'fitRoomToWalked',
  'detachRoomPart',
  'splitRoom',
  'mergeRooms',
  'pairRooms',
  'unpairRooms',
  'keepInside',
  'adoptRoom',
  'layBarrierFloor',
  'markEntrance',
  'unmarkEntrance',
  'addUse',
  'attachUse',
  'berthHere',
  'setSolid',
  'keepAboard',
  'layCrewPaths',
  'keepCrewPaths',
  'shadeFaces',
  'markEdges',
  'unlinkRooms',
  'groupRooms',
  'groupParts',
  'setGroup',
  'ungroup',
  'setGearMotion',
  'takeOutGear',
  'setGearStep',
  'mirrorGear',
  'setTurretPoints',
  'setTurretGunner',
  'takeOutTurretPiece',
  'clearTurretFrames',
  'joinFaces',
  'joinFlatFaces',
  'knifeCut',
  'arrayContents',
  'saveRoom',
  'placeRoom',
  'setPropFoot',
  'bakeRoomLight',
  'clearBakedLight',
  'applyDimFixes',
  'removeDimFix',
  'setTrimSheet',
  'mapToStrip',
  'snapToStrip',
  'setTrimBands',
  'refitStrip',
  'mapToBest',
  'mirrorTwin',
  'addScreen',
  'setScreenStyle',
  'setDesignColors',
  'addMark',
  'setMark',
  'placeDecal',
  'copyToDecal',
  'makeLens',
  'addPanelLines',
  'editPanelLines',
  'wrapHull',
]);

/** The palette planner's pixel budget for one call: a full palette's sources at 2048 px and as many sheet pixels. */
export const PLANNER_CALL_PIXELS: number = 125829120;

/** The ids of the door checks (door-state-empty, door-states-missing, door-leaf-outside-wall, door-leaf-hits, door-wall-uncut, door-narrow, door-switch-unset, door-switch-origin), in that order. Frozen. */
export const DOOR_MOTION_DIAGNOSTIC_IDS: readonly string[] = freeze([
  'door-state-empty',
  'door-states-missing',
  'door-leaf-outside-wall',
  'door-leaf-hits',
  'door-wall-uncut',
  'door-narrow',
  'door-switch-unset',
  'door-switch-origin',
  'door-switch-far',
]);

/** The note makeDoor gives when it couldn't find a door's sides: it got its motion states only. */
export const DOOR_SIDES_NOTE: string = "the door's sides weren't found, so it got its motion states only: choose a room or Outside for each side to add its doorway void, walk path and switches";

/** The note makeDoor gives for a level leaf (a hatch in a floor or ceiling): states and switches, no doorway void or walk path. */
export const DOOR_LEVEL_NOTE: string = 'the door lies level, so it got its motion states and switches but no doorway void or walk path: a hatch in a floor or ceiling needs a ladder';

/** The note makeDoor gives when a wall in front of the leaf was never cut. */
export const DOOR_WALL_NOTE: string = 'a wall in front of the leaf was never cut, so the door opens onto it: cut the opening first (adding a door between rooms cuts one)';

/** The note makeDoor gives when the wall has no pocket beside the opening, so the default motion is a swing. */
export const DOOR_NO_POCKET_NOTE: string = "there's no room in the wall beside the opening for the leaf to slide into, so the door swings: give the wall a pocket to make it slide";

/** makeDoor's refusal of a motion given with states false on a rebuild: the record would name a motion the door's states don't have. */
export const DOOR_MOTION_WITH_KEPT_STATES: string = 'a motion builds states 1 to 10, so give a motion or states false, not both';

/** The play-tested door sizes in feet: a hatch (40 by 80 in) and an interior door (38 by 80 in). Frozen. */
export const DOOR_PLAY_SIZES: {
    readonly hatch: {
        readonly widthFt: number;
        readonly heightFt: number;
    };
    readonly interior: {
        readonly widthFt: number;
        readonly heightFt: number;
    };
} = freeze({ hatch: { widthFt: 3.3333333333333335, heightFt: 6.666666666666667 }, interior: { widthFt: 3.1666666666666665, heightFt: 6.666666666666667 } });

/** DESIGN_MODULE_SLOTS: the six module slots a spacecraft holds in its properties, in the game's order. */
export const DESIGN_MODULE_SLOTS: readonly DesignModuleSlot[] = freeze(['cnc', 'hull', 'lifeSupport', 'maneuverDrive', 'powerPlant', 'capacitor']);

/** The jobs in the order crewRoles lists its rows. */
export const CREW_JOBS: readonly CrewJob[] = freeze(['navigator', 'helm', 'engineer', 'command', 'fireControl', 'shields', 'sensors', 'transporter', 'medic', 'powerRelay', 'turret']);

/** The jobs a ship needs a station for to fly itself: navigator, helm, engineer. */
export const FLIGHT_JOBS: readonly CrewJob[] = freeze(['navigator', 'helm', 'engineer']);

/** The report's sections, in the report's order. */
export const REPORT_SECTIONS: readonly ReportSection[] = freeze(['hull', 'engineering', 'fuel', 'sensors', 'shields', 'weapons', 'crew', 'quarters', 'damage']);

/** DEFAULT_QUALITY: the quality a design's numbers are worked out at until one is chosen (125). */
export const DEFAULT_QUALITY = 125;

/** The note an extrudeEdges gives when an edge with two faces grows a fin. */
export const EXTRUDE_FIN_NOTE: string = 'the fin shows from one side only, since the game culls back faces; add a back face or Shell the part';

/**
 * The note a Join or Separate gives when the hull volume the game counts can change: the game measures each Hull part's
 * outline on its own and sums them, so moving faces between Hull parts can change the count whether or not they overlap.
 */
export const HULL_VOLUME_NOTE: string = "the hull volume the game counts can change: it measures each Hull part's outline on its own and sums them. Check Hull volume in the status bar";

/** The edits live symmetry follows (liveSymmetryEdits): those that change a part's mesh in place. Not setForm and redraw: the core keeps a form symmetric itself, by drawing it as a half. Frozen. */
export const LIVE_SYMMETRY_OPS: readonly EditOp[] = freeze([
  'moveElements',
  'mergePoints',
  'mergeByDistance',
  'dissolve',
  'deleteElements',
  'slicePart',
  'cutPart',
  'loopCut',
  'pushPull',
  'inset',
  'bevelEdges',
  'bridge',
  'deformPart',
  'subdivideParts',
  'decimateParts',
  'shellPart',
  'extrudeEdges',
  'shadeFaces',
  'markEdges',
  'slideElements',
  'knifeCut',
  'setPoints',
  'setLines',
  'setAreas',
]);

/** The fewest segments a round shape may have. */
export const MIN_SEGMENTS = 3;

/** The segments a round shape has unless told otherwise. */
export const DEFAULT_SEGMENTS = 16;

/** The fewest rings a sphere may have. */
export const MIN_RINGS = 2;

/** The rings a sphere has unless told otherwise. */
export const DEFAULT_RINGS = 8;

/** The most copies array makes. */
export const MAX_ARRAY_COUNT = 1000;

/** The most segments a round shape may have (cylinder, cone, sphere, capsule, torus, revolve). */
export const MAX_SEGMENTS = 256;

/** The most rings a sphere may have. */
export const MAX_RINGS = 128;

/** The most sides a torus's tube may have. */
export const MAX_SIDES = 128;

/** The most corners a profile given to revolve may have. */
export const MAX_REVOLVE_POINTS = 128;

/** The most points one profile given to extrude or loft may have. */
export const MAX_PROFILE_POINTS = 512;

/** The most points a loft's sections may have in all. */
export const MAX_LOFT_POINTS = 8192;

/**
 * The most pixels one call may decode from the PNGs it is given, with the sheets it draws from them (planPalette,
 * markingLayer, bakeAtlas, fitToReference): 2^26, four 4,096 px squares. Counted from each PNG's header before any is
 * decoded.
 */
export const MAX_IMAGE_PIXELS: number = 67108864;

/** The weld distance, in feet: two corners within this of each other on every axis are one point (the game's FuzzyEquals). */
export const FUZZ: number = 0.00001;

/** The snap distance, in feet (about 3 mm): a hull tool makes a new point this near an existing one the same point, or refuses. */
export const SNAP_FT: number = 0.01;

/** Every part type's number by name ('Hull', 'RoomVoid', 'StationHelm', ...). */
export const PART_TYPES: Readonly<{
    readonly Mesh: 1;
    readonly DoorJig: 2;
    readonly WindowJig: 3;
    readonly Hull: 4;
    readonly Room: 5;
    readonly Door: 6;
    readonly Window: 7;
    readonly LandingGear: 8;
    readonly Lift: 9;
    readonly StatusAlert: 10;
    readonly StatusLifeSupport: 11;
    readonly StatusMission: 12;
    readonly PanelFTLDrive: 13;
    readonly PanelLifeSupport: 14;
    readonly PanelManeuverDrive: 15;
    readonly PanelPowerPlant: 16;
    readonly PanelSensor: 17;
    readonly PanelShield: 18;
    readonly PanelWeapon: 19;
    readonly StationCommand: 20;
    readonly StationEngineer: 21;
    readonly StationFireControl: 22;
    readonly StationHelm: 23;
    readonly StationMedic: 24;
    readonly StationNavigator: 25;
    readonly StationPowerRelay: 26;
    readonly StationSensor: 27;
    readonly StationShield: 28;
    readonly StationTransporter: 29;
    readonly ConsoleCommand: 30;
    readonly ConsoleEngineer: 31;
    readonly ConsoleFireControl: 32;
    readonly ConsoleHelm: 33;
    readonly ConsoleMedic: 34;
    readonly ConsoleNavigator: 35;
    readonly ConsolePowerRelay: 36;
    readonly ConsoleSensor: 37;
    readonly ConsoleShield: 38;
    readonly ConsoleTransporter: 39;
    readonly EnvironmentVoid: 40;
    readonly Camera: 41;
    readonly TroopPost: 42;
    readonly GroundVehicleParkingSpot: 43;
    readonly SpaceVehicleParkingSpot: 44;
    readonly SpaceVehicleLauncher: 45;
    readonly BerthCapt: 46;
    readonly BerthCrew: 47;
    readonly BerthOfficer: 48;
    readonly BerthPassenger: 49;
    readonly BerthTroop: 50;
    readonly GameTable: 51;
    readonly ContrailEmitter: 52;
    readonly HeadlightLens: 53;
    readonly NavLightLens: 54;
    readonly RotatingBeaconLens: 55;
    readonly StrobeLens: 56;
    readonly Turret: 57;
    readonly PodBay: 58;
    readonly Sketch: 59;
    readonly LaunchTubeJig: 60;
    readonly CuttingJig: 61;
    readonly SpaceVehicleLandingSystem: 62;
    readonly LightBulb: 63;
    readonly StatusWorldMap: 64;
    readonly Decal: 65;
    readonly EmpireFlag: 66;
    readonly EmpireName: 67;
    readonly ShipName: 68;
    readonly CaptName: 69;
    readonly DecalJig: 70;
    readonly HullVoid: 71;
    readonly RoomVoid: 72;
    readonly PathWalk: 73;
    readonly WalkPath: 73;
    readonly PathLadder: 74;
    readonly Ladder: 74;
    readonly PanelCapacitor: 75;
    readonly WaterVehicleParkingSpot: 76;
    readonly Barrier: 77;
    readonly RocketParkingSpot: 78;
    readonly Site: 79;
    readonly Tree: 80;
    readonly Shrub: 81;
    readonly Fence: 82;
    readonly CitizenPost: 83;
    readonly LivestockPost: 84;
    readonly SpacecraftParkingSpot: 85;
    readonly StationDesigner: 86;
    readonly LightLens: 87;
    readonly BerthName: 88;
    readonly BuildZone: 89;
    readonly ItemSpot: 92;
    readonly VehicleSpot: 93;
    readonly OldPlan: 94;
}> = freeze({
  Mesh: 1,
  DoorJig: 2,
  WindowJig: 3,
  Hull: 4,
  Room: 5,
  Door: 6,
  Window: 7,
  LandingGear: 8,
  Lift: 9,
  StatusAlert: 10,
  StatusLifeSupport: 11,
  StatusMission: 12,
  PanelFTLDrive: 13,
  PanelLifeSupport: 14,
  PanelManeuverDrive: 15,
  PanelPowerPlant: 16,
  PanelSensor: 17,
  PanelShield: 18,
  PanelWeapon: 19,
  StationCommand: 20,
  StationEngineer: 21,
  StationFireControl: 22,
  StationHelm: 23,
  StationMedic: 24,
  StationNavigator: 25,
  StationPowerRelay: 26,
  StationSensor: 27,
  StationShield: 28,
  StationTransporter: 29,
  ConsoleCommand: 30,
  ConsoleEngineer: 31,
  ConsoleFireControl: 32,
  ConsoleHelm: 33,
  ConsoleMedic: 34,
  ConsoleNavigator: 35,
  ConsolePowerRelay: 36,
  ConsoleSensor: 37,
  ConsoleShield: 38,
  ConsoleTransporter: 39,
  EnvironmentVoid: 40,
  Camera: 41,
  TroopPost: 42,
  GroundVehicleParkingSpot: 43,
  SpaceVehicleParkingSpot: 44,
  SpaceVehicleLauncher: 45,
  BerthCapt: 46,
  BerthCrew: 47,
  BerthOfficer: 48,
  BerthPassenger: 49,
  BerthTroop: 50,
  GameTable: 51,
  ContrailEmitter: 52,
  HeadlightLens: 53,
  NavLightLens: 54,
  RotatingBeaconLens: 55,
  StrobeLens: 56,
  Turret: 57,
  PodBay: 58,
  Sketch: 59,
  LaunchTubeJig: 60,
  CuttingJig: 61,
  SpaceVehicleLandingSystem: 62,
  LightBulb: 63,
  StatusWorldMap: 64,
  Decal: 65,
  EmpireFlag: 66,
  EmpireName: 67,
  ShipName: 68,
  CaptName: 69,
  DecalJig: 70,
  HullVoid: 71,
  RoomVoid: 72,
  PathWalk: 73,
  WalkPath: 73,
  PathLadder: 74,
  Ladder: 74,
  PanelCapacitor: 75,
  WaterVehicleParkingSpot: 76,
  Barrier: 77,
  RocketParkingSpot: 78,
  Site: 79,
  Tree: 80,
  Shrub: 81,
  Fence: 82,
  CitizenPost: 83,
  LivestockPost: 84,
  SpacecraftParkingSpot: 85,
  StationDesigner: 86,
  LightLens: 87,
  BerthName: 88,
  BuildZone: 89,
  ItemSpot: 92,
  VehicleSpot: 93,
  OldPlan: 94,
});

/**
 * A door's states by name, for setPartState: Closed 0 and Open 10, fully open (the game's AuScDoor::STATES,
 * OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:4501-4519; the in-between and locked states aren't set by the designer). Frozen.
 */
export const DOOR_STATES: {
    readonly Closed: 0;
    readonly Open: number;
} = freeze({ Closed: 0, Open: 10 });

/** Landing gear's states by name, for setPartState: Extended 0 and Retracted 10, fully retracted (AuScLandingGear::STATES). Frozen. */
export const GEAR_STATES: {
    readonly Extended: 0;
    readonly Retracted: number;
} = freeze({ Extended: 0, Retracted: 10 });

/**
 * A lift's state meshes by name: Car 0, DoorJig 1, CarOriginal 2 and RoomVoid 3 (AuScLift::STATES,
 * OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:5000-5007).
 * Frozen.
 */
export const LIFT_STATES: {
    readonly Car: 0;
    readonly DoorJig: 1;
    readonly CarOriginal: 2;
    readonly RoomVoid: 3;
} = freeze({ Car: 0, DoorJig: 1, CarOriginal: 2, RoomVoid: 3 });

/** The named face looks applyLook sets: face attributes, effect UVs and surface UVs. Frozen. */
export const LOOKS: Readonly<Record<CoreLookName, Look>> = freeze({
  "light strip": { surfaceEffect: 30, selfIllumination: 1, effectUV: 'frame' },
  "animated sign": { opacity: 0.8, surfaceEffect: 30, effectUV: 'frame' },
  "flat colour": { surfaceUV: 'zero' },
  glass: { opacity: 0.6 },
  lamp: { selfIllumination: 1, paintAlpha: 1 },
});

/** The names of each choice setting's values, by setting. */
export const CHOICES: Readonly<Record<string, readonly string[]>> = freeze({
  light: ['Dark', 'Bright', 'Dim'],
  door_access: ['Automatic', 'Standard', 'Lift', 'Hull Lift', 'Hull', 'Decor', 'Decor Automatic'],
  lift_gravity: ['Natural', 'Artificial', 'Zero'],
  posture: ['Sit', 'Sit Swivel 3D', 'Sit Stationary', 'Stand', 'Stand Stationary'],
  patient_posture: ['Sit', 'Sit Stationary', 'Stand', 'Stand Stationary', 'Prone'],
  post_posture: ['Stand', 'Sit', 'Stand Stationary', 'Sit Stationary', 'Prone'],
  gravity: ['Natural', 'Artificial', 'Zero'],
  hold: ['Inaccessible', 'Armory', 'Bar', 'Feeder', 'Fuel Coupling', 'Vehicle Bay', 'Hold', 'Pantry', 'Pharmacy', 'Wardrobe'],
  grade: ['Terrain', 'Level', 'Fill', 'Cut'],
  grass: ['Remove', 'Leave', 'Mow', 'Lawn'],
  rocks: ['Remove', 'Leave'],
  shrubs: ['Remove', 'Leave'],
  blend: ['Linear', 'Cosine'],
  trees: ['Remove', 'Leave'],
  fence_style: [
    'Posts',
    'Posts T',
    'Wire',
    'Wire T',
    'Range',
    'Range T',
    'Chain Link',
    'Chain Link Razor Wire',
    'Split Rail',
    'Wood Yard',
    'Sand Bag Wall',
    'Brick Wall',
    'Stone Wall',
    'Custom',
  ],
  switch: ['Off', 'On', 'None'],
});

/** Each setting's game field name (the member that stores it), which setPartSettings also takes. */
export const SETTING_ALIASES: Readonly<Record<string, string>> = freeze({
  light: 'm_InitLight',
  sunlit: 'm_IsSunlit',
  door_access: 'm_Access',
  door_locked: 'DOORBIT_InitLocked',
  door_remote_ship: 'DOORBIT_RemoteSpacecraft',
  door_remote_vehicle: 'DOORBIT_RemoteVehicle',
  door_stop: 'm_StopName',
  lift_gravity: 'm_GravityType',
  gravity: 'm_GravityType',
  gravity_up: 'm_GravityUp',
  access: 'm_Access',
  assoc_part: 'm_PartId',
  assoc_state: 'm_PartState',
  posture: 'm_Position',
  module: 'm_Module',
  effect: 'm_WhichEffect',
  patient_posture: 'm_PatientPos',
  color: 'm_Color',
  fade_linear: 'm_kL',
  fade_square: 'm_kQ',
  grade: 'm_Grade',
  grass: 'm_Grass',
  pavement: 'm_Pavement',
  rocks: 'm_Rocks',
  shrubs: 'm_Shrubs',
  blend: 'm_TerBlend',
  trees: 'm_Trees',
  plant: 'm_PlantCID',
  fence_style: 'm_Style',
});

/** The game's clearances the builders use (headroom, void insets, door size, switch reach, ...), each with its source. */
export const CLEARANCES: Readonly<{
    operatorSeatHeightFt: number;
    operatorDistanceFt: 2.33;
    operatorStandDistanceFt: 3.5;
    operatorDropFt: 1.5;
    operatorStandDropFt: 4.53;
    operatorMaxDropFt: number;
    patientOffsetFt: readonly [number, number, number];
    emitOffsetFt: readonly [number, number, number];
    launcherExitOffsetFt: readonly [number, number, number];
    turretBasePivotOffsetFt: readonly [number, number, number];
    turretGunPivotOffsetFt: readonly [number, number, number];
    turretGunEmitOffsetFt: readonly [number, number, number];
    turretGunnerOffsetFt: readonly [number, number, number];
    voidInsetFt: number;
    voidFloorInsetFt: 0;
    voidCeilingInsetFt: number;
    voidMinThicknessFt: 0.5;
    voidOverlapFt: number;
    headroomFt: number;
    headroomGuideFt: number;
    switchReachFt: number;
    pathHeightFt: number;
    doorMinWidthFt: number;
    doorMinHeightFt: number;
    switchHeightFt: number;
    doorwayInsetFt: number;
    hullDoorOutsideFt: number;
    consoleClearanceFt: 3.48;
    stationDeskHeightFt: number;
    doorThicknessFt: number;
    voidOpacity: 0.25;
}> = freeze({
  operatorSeatHeightFt: 1.6666666666666667,
  operatorDistanceFt: 2.33,
  operatorStandDistanceFt: 3.5,
  operatorDropFt: 1.5,
  operatorStandDropFt: 4.53,
  operatorMaxDropFt: 11.811023622047232,
  patientOffsetFt: [-3.994, -4.26, -1.969],
  emitOffsetFt: [0, 0, 0],
  launcherExitOffsetFt: [0, 295.2755905511808, 0],
  turretBasePivotOffsetFt: [0, 0, 2.543],
  turretGunPivotOffsetFt: [0, 1.482, 0.811],
  turretGunEmitOffsetFt: [0, 15.748, 1.312],
  turretGunnerOffsetFt: [0, -0.35, -13.365],
  voidInsetFt: 1.64041994750656,
  voidFloorInsetFt: 0,
  voidCeilingInsetFt: 0.328083989501312,
  voidMinThicknessFt: 0.5,
  voidOverlapFt: 0.9842519685039359,
  headroomFt: 9.186351706036735,
  headroomGuideFt: 9.84251968503936,
  switchReachFt: 9.84251968503936,
  pathHeightFt: 1.64041994750656,
  doorMinWidthFt: 3.1666666666666665,
  doorMinHeightFt: 6.56167979002624,
  switchHeightFt: 3.7729658792650875,
  doorwayInsetFt: 0.656167979002624,
  hullDoorOutsideFt: 3.64041994750656,
  consoleClearanceFt: 3.48,
  stationDeskHeightFt: 2.624671916010496,
  doorThicknessFt: 0.656167979002624,
  voidOpacity: 0.25,
});

/** The [width, height] in feet of a new screen, station, console, icon or post quad. */
export const DEFAULT_QUAD_SIZE_FT: Readonly<Record<"console" | "icon" | "post" | "screen" | "station", QuadSize>> = freeze({
  screen: [1.9685039370078719, 1.312335958005248],
  station: [3.28083989501312, 1.9685039370078719],
  console: [3.28083989501312, 5.577427821522304],
  icon: [6.56167979002624, 6.56167979002624],
  post: [3.28083989501312, 3.28083989501312],
});

/** The repair for each problem id that has one. */
export const REPAIR_FOR: Readonly<Record<string, string>> = freeze({
  "path-near-miss": 'snap-path-ends',
  "door-path-untied": 'tie-path-to-door',
  "void-past-wall": 'shrink-void-inside-room',
  "void-not-closed": 'close-void-shell',
  "network-split": 'join-network',
  "turret-view-turned": 'turn-turret-view',
  "gear-refused": 'store-gear-landed',
  "gear-no-obstruction": 'make-gear-solid',
  "hull-unstreamlined": 'streamline-hull',
  "piece-inside-out": 'turn-piece-outward',
  "turret-unused-frames": 'clear-turret-frames',
  "laid-on-edge": 'lay-flat',
  "room-void-no-group": 'name-room',
});

/** Every repair, by id, with its label. */
export const REPAIRS: Readonly<Record<string, {
    readonly label: string;
}>> = freeze({
  "snap-path-ends": { label: 'Snap the path ends together' },
  "tie-path-to-door": { label: "Tie the door's paths to its Open state" },
  "shrink-void-inside-room": { label: 'Set the room void back inside its room' },
  "close-void-shell": { label: 'Rebuild the room void as a closed shell' },
  "join-network": { label: 'Join the walk-path network' },
  "turn-turret-view": { label: "Turn the turret's view the right way up" },
  "store-gear-landed": { label: 'Store the landing gear landed' },
  "make-gear-solid": { label: "Have the landing gear's collision shapes made" },
  "streamline-hull": { label: 'Make the hull Atmospheric' },
  "turn-piece-outward": { label: 'Turn the faces to look outward' },
  "clear-turret-frames": { label: "Remove the turret's unused frames" },
  "lay-flat": { label: 'Lay it flat on the floor' },
  "name-room": { label: 'Give the room a name' },
});

/** The named views render and contactSheet take. */
export const VIEW_NAMES: readonly CoreViewName[] = freeze(['front', 'back', 'left', 'right', 'top', 'bottom', 'three-quarter', 'three-quarter-rear']);

/** renderScreen's options as a JSON schema (closed). The silhouette is bytes, which JSON can't carry. Frozen. */
export const SCREEN_OPTION_SCHEMA: ParamSchema = freeze({
  type: 'object',
  properties: {
    width: { type: 'integer', description: 'width in pixels' },
    height: { type: 'integer', description: 'height in pixels' },
    title: { type: 'string', description: 'the title' },
    labels: { type: 'array', items: { type: 'string' }, description: 'labels to show' },
    values: { type: 'array', items: { type: 'string' }, description: 'values to show' },
    palette: { type: 'string', description: "one of the style's palettes (LCARS: 'classic', 'blue', 'red')" },
    colours: {
      type: 'array',
      items: { type: 'array', items: { type: 'number', minimum: 0, maximum: 255 }, minItems: 3, maxItems: 3 },
      description: "accent colors [r, g, b] in place of the palette's",
    },
    font: {
      type: 'string',
      enum: ['sans', 'lcars'],
      description: "'sans' or 'lcars' (bundled), or a font's bytes (a font file read by the host; never its path)",
    },
    seed: { type: 'integer', description: 'the seed: the same seed draws the same texture' },
    silhouette: { description: "the schematic layout's ship: PNG bytes (bytes, a Uint8Array; JSON can't carry them)" },
    margin: { type: 'number', description: 'pixels of background kept round the art' },
    corners: { enum: ['filled', 'transparent'], description: "'transparent' clears what is outside the outline" },
    missing: { type: 'string', description: "what to put in place of a character the font lacks ('' leaves it out)" },
    panelFt: { type: 'number', description: "the panel's shorter side in feet (0.75)" },
    distanceFt: { type: 'number', description: 'how far it is read from, in feet (3.5)' },
    strict: { type: 'boolean', description: 'refuse the screen where text given is not shown, shortened or too small' },
  },
  required: ['width', 'height'],
  additionalProperties: false,
  description: "renderScreen's options",
});

/** The bake material's JSON schema (closed: atlasMaterial refuses other names). The image is bytes, which JSON can't carry. Frozen. */
export const ATLAS_MATERIAL_SCHEMA: ParamSchema = freeze({
  type: 'object',
  properties: {
    colour: {
      type: 'array',
      items: { type: 'number', minimum: 0, maximum: 255 },
      minItems: 3,
      maxItems: 4,
      description: 'one flat color [r, g, b] or [r, g, b, a], 0-255',
    },
    pattern: { enum: ['hullPlating'], description: "'hullPlating': plates drawn at the sheet's own resolution, so they stay crisp" },
    panelFt: { type: 'number', description: 'hullPlating: a plate side in feet (4 by default)' },
    seed: { type: 'integer', description: 'hullPlating: the seed' },
    tone: {
      type: 'array',
      items: { type: 'number', minimum: 0, maximum: 255 },
      minItems: 3,
      maxItems: 4,
      description: 'hullPlating: the base color [r, g, b] or [r, g, b, a], 0-255',
    },
    image: { description: "a tiling image's PNG bytes (bytes, a Uint8Array; JSON can't carry them)" },
    tileFt: { type: 'number', description: 'the feet one repeat of the image covers' },
    tint: {
      type: 'array',
      items: { type: 'number', minimum: 0, maximum: 255 },
      minItems: 3,
      maxItems: 4,
      description: 'a tint over the image [r, g, b] or [r, g, b, a], 0-255',
    },
  },
  additionalProperties: false,
  description: 'what to paint: { colour }, { pattern: "hullPlating", panelFt?, seed?, tone? }, or a tiling image { image, tileFt, tint? }',
});

/** The bake marking's JSON schema (closed: atlasMark refuses other names). The image is bytes. Frozen. */
export const ATLAS_MARK_SCHEMA: ParamSchema = freeze({
  type: 'object',
  properties: {
    image: { description: "the marking's PNG bytes (bytes, a Uint8Array; JSON can't carry them)" },
    at: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'its center on the ship [x, y, z], feet' },
    up: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'the way its top points [x, y, z]' },
    normal: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'the way it faces out [x, y, z]' },
    sizeFt: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[width, height] in feet' },
    depthFt: { type: 'number', description: 'how far along the normal it reaches surfaces, in feet (0.5 by default)' },
  },
  required: ['image', 'at', 'up', 'normal', 'sizeFt'],
  additionalProperties: false,
  description: 'a marking (registry, stripe) placed on the ship in world space',
});

/** One planPalette request's JSON schema (closed: planPalette refuses other names), each name the planner's. The image is bytes. Frozen. */
export const TEXTURE_REQUEST_SCHEMA: ParamSchema = freeze({
  type: 'object',
  properties: {
    name: { type: 'string', description: "the texture's name, as the plan reports it; each request's own" },
    image: { description: "the texture's PNG bytes (bytes, a Uint8Array; JSON can't carry them)" },
    tiles: { type: 'boolean', description: 'true for a tiling texture, which takes a slot of its own; false packs it into a shared sheet' },
    faces: {
      type: 'array',
      items: {
        anyOf: [
          {
            type: 'object',
            properties: {
              part: { type: 'integer', minimum: 0, maximum: 65535, description: 'the part id' },
              faces: {
                anyOf: [{ const: 'all' }, { type: 'array', items: { type: 'integer', minimum: 0 } }],
                description: "'all' (the default) or face numbers; a number takes the whole face",
              },
              state: {
                anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { const: 'all' }],
                description: "for a door, landing gear, lift or turret: one state's faces, or 'all' (the default)",
              },
              include: { enum: ['default', 'all'], description: "'all' also takes the flat-color, overlay and effect faces a whole part otherwise skips" },
            },
            required: ['part'],
            description: "one part's faces to lay out",
          },
          {
            type: 'object',
            properties: {
              part: { type: 'integer', minimum: 0, maximum: 65535, description: 'the part id' },
              face: { type: 'integer', minimum: 0, description: "the face's index" },
              state: { type: 'integer', minimum: 0, maximum: 255, description: "a door's, gear's, lift's or turret's state" },
            },
            required: ['part', 'face'],
            additionalProperties: false,
            description: 'one face',
          },
        ],
      },
      description: 'the faces that use it: UV selections ({ part, faces? }) or single faces ({ part, face })',
    },
    uvRegion: {
      type: 'array',
      items: { type: 'number', minimum: 0, maximum: 1 },
      minItems: 4,
      maxItems: 4,
      description: 'the part of the image [u0, v0, u1, v1] the faces use now; the whole image by default',
    },
    depth: { enum: ['auto', 1, 8, 32], description: "'auto' (the default) keeps every color; 1 or 8 quantize" },
    shareColours: { type: 'string', description: 'a group name: images of one group may share an indexed sheet' },
    library: { type: 'integer', minimum: 0, maximum: 128, description: 'a library texture id to use instead of the image (the image is still needed)' },
  },
  required: ['name', 'image', 'tiles', 'faces'],
  additionalProperties: false,
  description: 'one texture for the palette plan',
});

/**
 * The defaults and limits of atlasUV and bakeAtlas: imagePx (the sheet's side) and maxImagePx, marginPx between islands,
 * paddingPx round each, markDepthFt (a marking's reach along its normal) and platingPanelFt (hullPlating's plate side). Frozen.
 */
export const ATLAS_DEFAULTS: typeof CORE_ATLAS_DEFAULTS = freeze({ imagePx: 512, maxImagePx: 2048, marginPx: 8, paddingPx: 2, markDepthFt: 0.5, platingPanelFt: 4 });

/** planPalette's shared-sheet side: maxSheetPx, its default, and maxSheetPxLimit, the most it takes. Frozen. */
export const PLANNER_DEFAULTS: typeof CORE_PLANNER_DEFAULTS = freeze({ maxSheetPx: 2048, maxSheetPxLimit: 2048 });

/**
 * ICON_PART_TYPES: the 25 icon part types by type number (berths, posts, spots, launchers, the game table, the contrail
 * emitter, the pod bay, the landing system, light bulbs, the camera, trees, shrubs and Old Plans), which show Drydock's
 * own icons by default (opts.iconParts) and the game designer's pictures with 'game'; the landing system (Runway), 20 m by
 * 500 m, draws the game's runway picture in both. Frozen.
 */
export const ICON_PART_TYPES: readonly number[] = freeze([41, 42, 43, 44, 45, 46, 47, 48, 49, 50, 51, 52, 58, 62, 63, 76, 78, 80, 81, 83, 84, 85, 92, 93, 94]);

/** EFFECT_FRAMES_PER_SEC: the game's surface effects step 6 frames a second (render/effect-clock.ts, a port of the designer's clock). */
export const EFFECT_FRAMES_PER_SEC = 6;

/** EFFECT_CLOCK_START: the effect clock where the game's designer starts it, { step: 0, rand: 0 }. Frozen. */
export const EFFECT_CLOCK_START: EffectClock = freeze({ step: 0, rand: 0 });

/**
 * What a render says when it draws faces painted in theme colors without themeColors given: they show the game
 * designer's colors (blue, near black and gold), and in game a ship shows its empire's.
 */
export const THEMED_FACES_NOTE: string = "faces painted in theme colors show the game designer's colors (blue, near black and gold); in game a ship shows its empire's (pass themeColors for those)";

/** The screen layouts renderScreen draws, by name: the aspect ratios (width ÷ height) each fits, and its default title. Frozen. */
export const SCREEN_LAYOUTS: Readonly<Record<CoreScreenLayoutName, {
    readonly aspect: readonly [number, number];
    readonly title: string;
}>> = freeze({
  frame: { aspect: [0.25, 4], title: 'OPERATIONS' },
  header: { aspect: [0.25, 8], title: 'OPERATIONS' },
  sidebarMenu: { aspect: [0.25, 4], title: 'MAIN MENU' },
  split: { aspect: [0.25, 4], title: 'OPERATIONS' },
  schematic: { aspect: [0.25, 4], title: 'SCHEMATIC' },
  readoutGrid: { aspect: [0.25, 4], title: 'STATUS' },
  keypad: { aspect: [0.25, 3], title: 'ACCESS' },
  alert: { aspect: [0.2, 6], title: 'RED ALERT' },
  doorPanel: { aspect: [0.15, 2.5], title: 'QUARTERS' },
  consoleStrip: { aspect: [0.1, 12], title: 'CONSOLE' },
  wallDisplay: { aspect: [0.3, 8], title: 'OPERATIONS' },
});

/** In flight: doors open, landing gear retracted, crew can unlock doors. The geometry queries' default. */
export const FLIGHT_STATE: DesignState = freeze({ doors: 'open', gear: 'retracted', canUnlockDoors: true });

/** Landed: doors open, landing gear extended, crew can unlock doors. */
export const LANDED_STATE: DesignState = freeze({ doors: 'open', gear: 'extended', canUnlockDoors: true });

/** The structures the game's Design Properties dialog offers, by name: Starship 1, Spaceship 2, Station 4. Frozen. */
export const SPACECRAFT_STRUCTURES: Readonly<{
    Starship: 1;
    Spaceship: 2;
    Station: 4;
}> = freeze({ Starship: 1, Spaceship: 2, Station: 4 });

/** The streamlining the game's Design Properties dialog offers, by name: Unstreamlined 0, Atmospheric 1, Sea Surface 2, Submersible 3. Frozen. */
export const STREAMLINING: Readonly<{
    Unstreamlined: 0;
    Atmospheric: 1;
    'Sea Surface': 2;
    Submersible: 3;
}> = freeze({ Unstreamlined: 0, Atmospheric: 1, "Sea Surface": 2, Submersible: 3 });

/** How a ship lands, by name: Belly 0 (+z up), Tail 1 (+y up). Frozen. */
export const LANDING_ORIENTATIONS: Readonly<{
    Belly: 0;
    Tail: 1;
}> = freeze({ Belly: 0, Tail: 1 });

/** How a station is turned when it is put in orbit, by the names the game's Design Properties dialog shows. Frozen. */
export const ORBIT_ORIENTATIONS: Readonly<{
    Random: 0;
    Upright: 1;
    'Upside Down': 2;
    'Nose Down': 3;
    'Tail Down': 4;
    'Port Side Down': 5;
    'Starboard Side Down': 6;
}> = freeze({ Random: 0, Upright: 1, "Upside Down": 2, "Nose Down": 3, "Tail Down": 4, "Port Side Down": 5, "Starboard Side Down": 6 });

/** The views fitToReference takes. Frozen. */
export const REFERENCE_VIEWS: readonly ReferenceView[] = freeze(['front', 'back', 'left', 'right', 'top', 'bottom']);

/**
 * BIT_HIDE: the game's hide flag in a part's header bits (AuScPart BIT_Hide,
 * OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.h:1413). Its designer neither draws nor snaps to a hidden part.
 */
export const BIT_HIDE = 1;

/**
 * BIT_LOCK: the game's lock flag in a part's header bits (AuScPart BIT_Lock,
 * OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.h:1414). Its designer refuses to change a locked part
 * (OpenShoresMain@ae5f268 src/lib/data/designs/audesign.cpp:1448); Drydock's view also won't pick it by click or box,
 * while it stays drawn and a snap target.
 */
export const BIT_LOCK = 2;

/** The companion with nothing in it: no station-set overrides, no probes. A copy of it is what readCompanion gives for an unreadable file. */
export const EMPTY_COMPANION: Companion = freeze(standsForEmpty({
  version: 1,
  stationSets: {},
  probes: [],
  references: [],
  symmetry: {},
  links: {},
  sketches: [],
  names: {},
  hiddenFaces: {},
  doors: {},
  other: {},
}));

/** How far above a floor, in feet, the floor view cuts when nobody says: under the standing eye, so walls read as a plan (Drydock's own choice). */
export const FLOOR_CUT_ABOVE_FT = 5;

/**
 * How near, in feet, a part's box centre must be to a station's screen centre or crew spot to join its set: the
 * community's median standing distance from screen to operator, CLEARANCES.operatorStandDistanceFt (Drydock's own rule).
 */
export const SET_REACH_FT: number = 3.5;

/** The longest side in feet a part's box may have and still join a station set: 3 m (Drydock's own rule). */
export const SET_PART_MAX_FT: number = 9.84251968503936;

/** PROP_PART_TYPES: by part type number, the types a prop may hold, each with its role and how a placed copy takes its group. */
export const PROP_PART_TYPES: Readonly<Partial<Record<number, PropPartType>>> = freeze({
  1: { role: 'roomDecor', group: 'room' },
  4: { role: 'shape', group: 'keep' },
  6: { role: 'door', group: 'keep' },
  10: { role: 'fitting', group: 'room' },
  11: { role: 'fitting', group: 'room' },
  12: { role: 'fitting', group: 'room' },
  13: { role: 'fitting', group: 'room' },
  14: { role: 'fitting', group: 'room' },
  15: { role: 'fitting', group: 'room' },
  16: { role: 'fitting', group: 'room' },
  17: { role: 'fitting', group: 'room' },
  18: { role: 'fitting', group: 'room' },
  19: { role: 'fitting', group: 'room' },
  20: { role: 'station', group: 'room' },
  21: { role: 'station', group: 'room' },
  22: { role: 'station', group: 'room' },
  23: { role: 'station', group: 'room' },
  24: { role: 'station', group: 'room' },
  25: { role: 'station', group: 'room' },
  26: { role: 'station', group: 'room' },
  27: { role: 'station', group: 'room' },
  28: { role: 'station', group: 'room' },
  29: { role: 'station', group: 'room' },
  30: { role: 'station', group: 'room' },
  31: { role: 'station', group: 'room' },
  32: { role: 'station', group: 'room' },
  33: { role: 'station', group: 'room' },
  34: { role: 'station', group: 'room' },
  35: { role: 'station', group: 'room' },
  36: { role: 'station', group: 'room' },
  37: { role: 'station', group: 'room' },
  38: { role: 'station', group: 'room' },
  39: { role: 'station', group: 'room' },
  42: { role: 'fitting', group: 'room' },
  46: { role: 'fitting', group: 'room' },
  47: { role: 'fitting', group: 'room' },
  48: { role: 'fitting', group: 'room' },
  49: { role: 'fitting', group: 'room' },
  50: { role: 'fitting', group: 'room' },
  51: { role: 'fitting', group: 'room' },
  53: { role: 'fitting', group: 'keep' },
  54: { role: 'fitting', group: 'keep' },
  55: { role: 'fitting', group: 'keep' },
  56: { role: 'fitting', group: 'keep' },
  57: { role: 'turret', group: 'keep' },
  63: { role: 'fitting', group: 'room' },
  64: { role: 'fitting', group: 'room' },
  66: { role: 'fitting', group: 'keep' },
  67: { role: 'fitting', group: 'keep' },
  68: { role: 'fitting', group: 'keep' },
  69: { role: 'fitting', group: 'keep' },
  71: { role: 'doorHelper', group: 'keep' },
  72: { role: 'doorHelper', group: 'room' },
  73: { role: 'doorHelper', group: 'keep' },
  75: { role: 'fitting', group: 'room' },
  87: { role: 'fitting', group: 'room' },
  88: { role: 'fitting', group: 'room' },
  92: { role: 'fitting', group: 'room' },
});

/** PROP_REFUSED: by part type number, every other part type, with why a prop can't hold it yet. */
export const PROP_REFUSED: Readonly<Partial<Record<number, string>>> = freeze({
  2: "it is a designer's jig, a tool for making other parts",
  3: "it is a designer's jig, a tool for making other parts",
  5: 'a room belongs to its design; a prop placed in a room takes that room as its group',
  7: 'it belongs to the surface it sits on, so it stays with the design',
  8: 'it is laid out against the whole ship, so it stays with the design',
  9: 'it is laid out against the whole ship, so it stays with the design',
  40: 'a void outside a door shapes the ship around it, so it stays with the design',
  41: 'it is placed for the ship as a whole, one at a time, so it stays with the design',
  43: 'it is laid out against the whole ship, so it stays with the design',
  44: 'it is laid out against the whole ship, so it stays with the design',
  45: 'it is laid out against the whole ship, so it stays with the design',
  52: 'it is placed for the ship as a whole, one at a time, so it stays with the design',
  58: 'it is laid out against the whole ship, so it stays with the design',
  59: "it is a designer's note, not a part of the ship",
  60: "it is a designer's jig, a tool for making other parts",
  61: "it is a designer's jig, a tool for making other parts",
  62: 'it is laid out against the whole ship, so it stays with the design',
  65: 'it belongs to the surface it sits on, so it stays with the design',
  70: "it is a designer's jig, a tool for making other parts",
  74: "a ladder joins the design's own floors, so it stays with the design",
  76: 'it is laid out against the whole ship, so it stays with the design',
  77: 'a barrier shapes how crew walk through the design, so it stays with the design',
  78: 'it is laid out against the whole ship, so it stays with the design',
  79: 'it is a building part, and props are for ships',
  80: 'it is a building part, and props are for ships',
  81: 'it is a building part, and props are for ships',
  82: 'it is a building part, and props are for ships',
  83: 'it is a building part, and props are for ships',
  84: 'it is a building part, and props are for ships',
  85: 'it is a building part, and props are for ships',
  86: 'it is a building part, and props are for ships',
  89: 'it is a building part, and props are for ships',
  93: 'it is laid out against the whole ship, so it stays with the design',
  94: "it is a designer's note, not a part of the ship",
});

/** PART_NAME_MAX: the longest part name setPartName takes, in characters after trimming (64). */
export const PART_NAME_MAX = 64;

/** Each game library texture's average colour as [r, g, b] from 0 to 255, by texture id; null where the id has no image. Frozen. */
export const LIBRARY_COLOURS: readonly (readonly [number, number, number] | null)[] = freeze([
  [170, 131, 70],
  [154, 152, 150],
  [131, 127, 124],
  [148, 131, 109],
  [156, 143, 121],
  [156, 131, 92],
  [172, 146, 107],
  [220, 221, 224],
  [202, 199, 197],
  [86, 87, 86],
  [146, 114, 68],
  [136, 132, 127],
  [166, 130, 90],
  [131, 112, 93],
  [143, 115, 83],
  [63, 51, 43],
  [60, 49, 41],
  [92, 83, 75],
  [102, 99, 92],
  [120, 112, 104],
  [141, 131, 123],
  [150, 113, 77],
  [167, 126, 91],
  [181, 148, 101],
  [171, 138, 95],
  [221, 97, 15],
  [61, 98, 129],
  [170, 206, 206],
  [201, 209, 211],
  [214, 216, 223],
  [52, 52, 55],
  [52, 51, 53],
  [52, 56, 59],
  [154, 149, 149],
  [142, 130, 112],
  [186, 140, 103],
  [226, 141, 43],
  [61, 61, 60],
  [128, 128, 128],
  [166, 170, 168],
  [176, 121, 95],
  [142, 117, 83],
  [146, 124, 94],
  [135, 135, 137],
  [36, 36, 36],
  [119, 121, 63],
  [183, 184, 183],
  [197, 146, 89],
  [118, 64, 18],
  [72, 82, 65],
  [201, 183, 156],
  [155, 156, 159],
  [157, 128, 101],
  [157, 115, 74],
  [187, 187, 187],
  [116, 143, 137],
  [78, 78, 78],
  [105, 105, 100],
  [105, 100, 94],
  [106, 104, 99],
  [124, 120, 116],
  [124, 124, 124],
  [117, 92, 84],
  [20, 19, 17],
  [182, 142, 91],
  [165, 166, 161],
  [154, 154, 154],
  [157, 124, 119],
  [80, 113, 143],
  [129, 162, 192],
  [100, 140, 177],
  [156, 107, 64],
  [125, 111, 103],
  [84, 79, 65],
  [112, 120, 115],
  [99, 67, 48],
  [97, 83, 78],
  [71, 59, 58],
  [68, 67, 74],
  [154, 152, 150],
  [127, 116, 106],
  [184, 184, 184],
  [179, 178, 176],
  [161, 153, 141],
  [188, 114, 80],
  [84, 74, 64],
  [113, 111, 87],
  [162, 139, 107],
  [115, 106, 91],
  [99, 92, 91],
  [90, 115, 99],
  [28, 23, 20],
  [148, 75, 42],
  [229, 229, 229],
  [48, 46, 40],
  [204, 204, 204],
  [70, 71, 67],
  [43, 40, 38],
  [198, 143, 98],
  [209, 141, 97],
  [169, 141, 120],
  [139, 87, 51],
  [184, 182, 184],
  [183, 166, 129],
  [128, 107, 78],
  [137, 87, 49],
  [135, 135, 135],
  [53, 50, 47],
  [127, 80, 51],
  [127, 75, 46],
  [126, 79, 50],
  [103, 122, 83],
  [103, 121, 79],
  [103, 122, 82],
  [106, 87, 76],
  [177, 177, 177],
  [139, 133, 124],
  [144, 144, 138],
  [144, 139, 132],
  [146, 143, 137],
  [145, 148, 152],
  [134, 120, 85],
]);

/**
 * The host's refusal of an amend (CheckClient.amend) whose version isn't the version of the last step that moved the
 * history (CheckHost.lastStepVersion): another step came after the one it would replace. Compare a refusal's message
 * with it to tell this case from core's refusal of the edits.
 */
export const AMEND_STALE: string = 'the step to adjust is no longer the last one: another step came after it';

/** The checks of the interior (interiorProblems), by id: how bad each is, what it finds, and the edit that mends it. PROBLEM_IDS has the others. */
export const INTERIOR_CHECKS: Readonly<Record<string, InteriorCheckInfo>> = freeze({
  'walked-faces-coincide': { severity: 'warning', what: "two faces of one walkable part lie on one another, so the game's inside test goes wrong there", fix: 'refitWalked' },
  'walked-stacked': { severity: 'warning', what: 'one walkable part holds shells that touch or stand on one another', fix: 'refitWalked' },
  'room-outgrown': { severity: 'warning', what: 'a part edited by hand no longer fits its room', fix: 'letDrydockKeep' },
  'corridor-folds': { severity: 'warning', what: 'a hallway whose path folds over at a corner, bends too tightly or runs through itself', fix: null },
  'walked-short': { severity: 'warning', what: 'a room divided into areas whose walkable parts leave out some of it, or hold one place twice', fix: 'refitWalked' },
  'trim-short': { severity: 'warning', what: 'a room trimmed to the hull whose walkable space goes on outside it', fix: 'refitWalked' },
  'room-not-checked': { severity: 'warning', what: "a room for which some checks couldn't be worked out, so that they are left out of the list", fix: null },
  'filled-kept': { severity: 'warning', what: "a room from a hull part that can't be filled any more, so it keeps the space it had", fix: null },
  'patch-gap': { severity: 'warning', what: 'a place in a turned room that no patch holds, between two that nearly do', fix: 'refitWalked' },
  'rooms-overlap': { severity: 'warning', what: 'two walkable parts that differ in group, gravity or access share a place', fix: 'keepInside' },
  'rooms-apart': { severity: 'warning', what: 'a gap in no room between a room and the one it is cut out of, where people walk from one into the other', fix: 'refitWalked' },
  'platform-outside': { severity: 'warning', what: 'a platform that reaches out of its room, or whose room is gone', fix: null },
  'rooms-gap': { severity: 'warning', what: "a connection that couldn't follow", fix: 'closeGap' },
  'floor-on-room-below': { severity: 'warning', what: 'a walked floor touches the walked top of another room: people fall through, or jump into it', fix: null },
  'floor-thin': { severity: 'warning', what: "a slab the game's sight test sees through", fix: 'layBarrierFloor' },
  'barrier-tied': { severity: 'warning', what: 'barriers tied to a door or landing gear, which stop nobody in the game', fix: null },
  'door-low': { severity: 'warning', what: "a door lower than the game's doors", fix: null },
  'lift-stop-name-twice': { severity: 'warning', what: "two lifts have a stop of one name, and the game ties each to the other's door", fix: 'setLiftLink' },
  'lift-doorway-in-car': { severity: 'warning', what: "a stop's doorway reaches into the car, so a rider there may be in either room", fix: null },
  'lift-doorway-idle': { severity: 'warning', what: "someone's place is inside a lift's doorway, and holds the lift at every stop", fix: null },
  'remote-door-no-inside-path': { severity: 'warning', what: "a remote door with no path tied to its Open state into the room behind it: a ship inside can't open it", fix: null },
  'hangar-no-gravity': { severity: 'note', what: 'a hangar in a ship with no gravity module: a landed ship moors only in an atmosphere', fix: null },
  'steps-not-walked': { severity: 'warning', what: 'stairs or a slope that people fall through, or that something stops them on', fix: null },
  'room-not-walked': { severity: 'error', what: 'a room for people with no walkable space in the ship', fix: 'refitWalked' },
  'walked-off-ship': { severity: 'warning', what: 'people here leave the ship; in flight they are left behind', fix: 'keepAboard' },
  'seat-arrival': { severity: 'warning', what: 'a seat in another walkable part than its last path joint: crew wait two minutes', fix: null },
  'floor-not-meant': { severity: 'note', what: "a small walked floor over the room's own: people climb onto it", fix: null },
  'room-turned-unlit': { severity: 'note', what: "a floor that faces another way than the ship's up, dark with no light baked into it", fix: 'bakeRoomLight' },
  'launcher-door-shared': { severity: 'warning', what: 'one door in the line of two launchers: the game opens it for one', fix: null },
  'launcher-exit-inside': { severity: 'warning', what: "a launcher's exit is inside the hull", fix: null },
  'runway-no-spot': { severity: 'warning', what: 'a runway with no space or rocket spot to bring vehicles to', fix: null },
  'parking-not-in-room': { severity: 'warning', what: 'a parking spot with no room over it', fix: null },
  'room-no-way-in': { severity: 'note', what: 'a room for people that no door, opening, stairs, ladder, ramp or lift leads into', fix: null },
  'room-dark-ceiling': { severity: 'note', what: "a room whose plain ceiling doesn't glow, with nothing else that lights it", fix: 'setRoom' },
  'pieces-cross': { severity: 'note', what: 'two pieces in a room that run into each other by more than 2 cm', fix: null },
  'wall-gap': { severity: 'note', what: 'open edges of two wall pieces that nearly meet', fix: null },
  'face-turned': { severity: 'note', what: 'an open sheet that shows its back to the room, where the game draws nothing', fix: null },
});

/** How a walked space is fitted unless something else is asked: 1.9 m of headroom, floors up to 45 degrees, 0.2 m in from the walls, 7.5 cm off the floor and 20 cm off the sides at most. */
export const FIT_DEFAULTS: FitOptions = freeze({ headroomFt: 6.2335958005249275, maxSlopeDeg: 45, insetFt: 0.656167979002624, floorFt: 0.24606299212598398, sideFt: 0.656167979002624, maxFaces: 64 });

/** The turns per patch offered for gravity that turns, in degrees; the first is the default. */
export const TURNS_PER_PATCH_DEG: readonly number[] = freeze([15, 22.5, 30, 45]);
