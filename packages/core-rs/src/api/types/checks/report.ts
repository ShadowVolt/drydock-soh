// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../format/binary';

/** A system's module, the module quality and its volume in cubic meters (AuScReportSysVol). */
export interface SysVol {
    module: number;
    quality: number;
    volume: number;
}

export interface Box {
    min: Vec3;
    max: Vec3;
}

/** AuScReportStation. `type` is the part type; `typeName` its name in PART_NAMES. */
export interface ReportStation {
    module: number;
    quality: number;
    type: number;
    typeName: string;
    /** The room void holding the operator: RoomVoidContainingLoc(OperatorLoc(), .5) (OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.cpp:2064), 0 for none. */
    roomId: number;
    /** WhichEffect: the effect index of engineer, fire control and transporter stations, else 0. */
    effect: number;
}

/** AuScReportTransporterStation: a station plus its number of pads. */
export interface ReportTransporter extends ReportStation {
    pads: number;
}

/** AuScReportTurret. */
export interface ReportTurret {
    module: number;
    quality: number;
    /** The room void holding the gunner: RoomVoidContainingLoc(OperatorLoc(), .5) (OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.cpp:2034), 0 for none. */
    roomId: number;
}

/** AuScReportServicePanel. */
export interface ReportServicePanel {
    type: number;
    typeName: string;
}

/** AuScReportStatusDisplay. */
export interface ReportStatusDisplay {
    type: number;
    typeName: string;
    /** For a life support status: the group (room) name of the part it watches, else ''. */
    roomName: string;
    associatedPartId: number;
}

/** AuScReportGameTable. */
export interface ReportGameTable {
    /**
     * The room void holding the table's centre: RoomVoidContainingLoc(Center(), .5)
     * (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5756), never 0.
     */
    roomId: number;
}

/** One lift stop (AuLiftStop): its name and the door with the same stop name, 0 for none. */
export interface ReportLiftStop {
    name: string;
    doorId: number;
}

/** A part architect who is not the design's architect. `id` is the decimal architect id. */
export interface PartArchitect {
    id: string;
    name: string;
}

/** Keyed by part id. */
export type ByPart<T> = Record<number, T>;

export interface ShipReport {
    architectId: number;
    architectName: string | null;
    designDesc: string | null;
    designId: number;
    designName: string | null;
    partArchitects: PartArchitect[];
    /** Design state (low nibble of the version/state byte): 0 Edit, 1 Final, 2 Deleted, 3 FinalAssembly. */
    state: number;
    landingOrient: number | null;
    stationOrient: number | null;
    streamline: number;
    structure: number;
    hull: SysVol;
    /**
     * The hull volume, m³, measured as Finalize measures it (AuScParts::HullVolume, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5252-5285;
     * geometry/volume.ts), from the design's geometry rather than the stored property. 0 when not computed.
     */
    hullVolume: number;
    /** The hull volume stored in the design's properties (the last HullVolume the game saved), for comparison. */
    storedHullVolume: number;
    /**
     * True when the hull volume isn't computed because a hull reaches past the game's size limit (800 m from the origin;
     * the game refuses to finalize such a design): `hullVolume` is then 0, and the checks and values that depend on it
     * are listed as not checked and not computed.
     */
    hullVolumeNotComputed: boolean;
    /** The hulls past that limit, in part order (empty when the volume is computed). */
    hullsOutOfBounds: number[];
    /** Box of the non-omitted Hull parts' vertices (HullExtents); null when there are none. */
    hullExtents: Box | null;
    /** Box of every non-omitted part (ModelExtents); null when no part has extents. */
    modelExtents: Box | null;
    armorVolume: number;
    bays: ByPart<SysVol>;
    capacitor: SysVol;
    cryoBerthVolume: number;
    ftlDrives: ByPart<SysVol>;
    fuelVolume: number;
    holdVolume: number;
    lifeSupport: SysVol;
    maneuverDrive: SysVol;
    powerPlant: SysVol;
    sensor: SysVol;
    shield: SysVol;
    skeletonVolume: number;
    turrets: ByPart<ReportTurret>;
    quality: number;
    cncModule: number;
    cncQ: number;
    commandStations: ByPart<ReportStation>;
    crewStations: ByPart<ReportStation>;
    transporters: ByPart<ReportTransporter>;
    designerStations: ByPart<ReportStation>;
    servicePanels: ByPart<ReportServicePanel>;
    statusDisplays: ByPart<ReportStatusDisplay>;
    lifts: ByPart<ReportLiftStop[]>;
    gameTables: ByPart<ReportGameTable>;
    citizenPosts: number[];
    guardPosts: number[];
    livestockPosts: number[];
    vehicleLaunchers: number[];
    vehicleLandingSystems: number[];
    captBerths: number;
    crewBerths: number;
    officerBerths: number;
    passengerBerths: number;
    troopBerths: number;
    parkGround: number;
    parkRocket: number;
    parkSpace: number;
    parkSpacecraft: number;
    parkWater: number;
    hasBar: boolean;
    hasPantry: boolean;
    faceCount: number;
    triangleCount: number;
}

/** What the ship's systems make of one door, as AuScParts::DoorStates sorts it when a ship is built. */
export interface DoorFact {
    readonly part: number;
    /** IsHullDoor: access Hull or Hull Lift, opened from the command seat's Hull Doors. */
    readonly hull: boolean;
    /** DOORBIT_RemoteSpacecraft: opened by a remote request from a spacecraft. */
    readonly remoteShip: boolean;
    /** DOORBIT_RemoteVehicle: opened by a remote request from a vehicle. */
    readonly remoteVehicle: boolean;
    /** The door's stop name when the game finds the lift it opens on (TurboLiftForDoor); null when it isn't a lift door. */
    readonly stop: string | null;
    /** True when a vehicle launcher's way out passes through the door shut (LauncherForDoor): a launch tube door. */
    readonly launcher: boolean;
}
