// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { DoorFact } from './report';

export type CrewJob = 'navigator' | 'helm' | 'engineer' | 'command' | 'fireControl' | 'shields' | 'sensors' | 'transporter' | 'medic' | 'powerRelay' | 'turret';

export interface CrewRow {
    readonly job: CrewJob;
    readonly part: number;
    /** The part type's name in the game ('Helm Station'). */
    readonly name: string;
    /** The name of the room the operator stands in (the report's room, RoomVoidContainingLoc); null when in none. */
    readonly room: string | null;
    /** The module a user picks for it (engineer, fire control, medic, sensor, shield, transporter, turret); null for the rest. */
    readonly module: number | null;
    /** The ids of the problems that name this part, in the order the checks gave them, each once. */
    readonly problems: readonly string[];
}

/** What the ship's systems make of one door (checks/report.ts doorFacts). */
export type CrewDoor = DoorFact;

export interface CrewRoles {
    /** A row per station, console and turret, by job in CREW_JOBS order, then by part id. */
    readonly rows: readonly CrewRow[];
    /** The flight jobs (navigator, helm, engineer) no station does. */
    readonly missing: readonly CrewJob[];
    /** Every flight job has a station crew reach: a berth's occupant sits there or walks a clear straight line to it (crewReach), or the ship has walk paths and the station has a place to stand and no station-unreachable problem. */
    readonly fliesItself: boolean;
    /** Command seats and officer berths; ready when there is one of each. */
    readonly officer: {
        readonly seats: number;
        readonly berths: number;
        readonly ready: boolean;
    };
    /** Bays whose fire control station crew reach (as for fliesItself), of all the bays. */
    readonly bays: {
        readonly crewed: number;
        readonly of: number;
    };
    /**
     * Null when the ship has no transporter station. A ship can hold several, and the game gives each its own range from its
     * own quality (DaVessel::TransporterRange, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.h:4823-4833);
     * `rangeM` is the first one's, the transporter with the lowest part id that holds a module.
     */
    readonly transporter: {
        readonly pads: number;
        readonly rangeM: number;
        readonly needs: readonly ('module' | 'pads' | 'sensors' | 'operator')[];
    } | null;
    readonly berths: Readonly<Record<'captain' | 'officer' | 'crew' | 'passenger' | 'troop' | 'cryo', number>>;
    /** How many people the life support keeps, by the game's rule; null when Drydock has no figures for its module. */
    readonly lifeSupportFor: number | null;
    readonly doors: readonly CrewDoor[];
}
