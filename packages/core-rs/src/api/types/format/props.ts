// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

export interface Bay {
    partId: number;
    m3: number;
}

export interface ScModules {
    cnc: number;
    hull: number;
    lifeSupport: number;
    maneuverDrive: number;
    powerPlant: number;
    capacitor: number | null;
}

export interface SpacecraftProps {
    kind: 'spacecraft';
    version: number;
    checklist: Uint8Array | null;
    hullVolume: number;
    landingOrient: number | null;
    modules: ScModules;
    stationOrient: number | null;
    streamline: number;
    structure: number;
    minQuality: number;
    armor: number | null;
    bays: Bay[];
    capacitor: number;
    cryoBerths: number;
    ftl: Bay[];
    fuel: number;
    hold: number;
    lifeSupport: number;
    maneuverDrive: number;
    powerPlant: number;
    sensors: number;
    shields: number;
    skeleton: number | null;
}

export interface BdModules {
    hull: number;
    lifeSupport: number;
    powerPlant: number;
    capacitor: number;
}

export interface BuildingProps {
    kind: 'building';
    version: number;
    checklist: Uint8Array | null;
    hullVolume: number;
    modules: BdModules;
    structure: number;
    /**
     * The one industry byte of versions 3 and 4 (AuBdDesign::operator<<, OpenShoresMain@5972fc2
     * src/lib/data/designs/aubddesign.cpp:748-753); null at other versions.
     */
    industryId: number | null;
    /**
     * The intended industries of version 5 on, as stored: a u8 count and that many u8 ids (AuBdReport::ReadIndustries
     * and WriteIndustries, OpenShoresMain@5972fc2 src/lib/data/designs/aubdreport.cpp:4802-4826). The game writes version
     * 5 only for a building with more than one industry (OpenShoresMain@5972fc2 src/lib/data/designs/aubddesign.cpp:695-704).
     * Kept as stored, so a file round-trips byte for byte; the game drops IID_None and ids from IID_Count up when it
     * reads them, and keeps each id once. Null before version 5.
     */
    industries: number[] | null;
    arena: number;
    armor: number;
    auditorium: number;
    bays: Bay[];
    capacitor: number;
    fuel: number | null;
    hold: number;
    homesL: number;
    homesM: number;
    homesS: number;
    lifeSupport: number;
    lounge: number;
    offices: number;
    powerPlant: number;
    sensors: number;
    shields: number;
    shops: number;
    skeleton: number | null;
    store: number;
}
