// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { ScSystem } from '../checks/data';
import type { ModuleInfo } from '../checks/modules';

/** A station's, console's or turret's module, and what else fits it. */
export interface PartModule {
    readonly part: number;
    /** The system the part's module drives (partModuleSystem). */
    readonly system: ScSystem;
    /** The module it stores, by commodity id. */
    readonly module: number;
    /** The modules that fit it, by id: every module of its system. */
    readonly fits: readonly ModuleInfo[];
    /**
     * Whether the ship uses this part's module. A ship has one shield and one sensor module, the one of station `first`
     * (countingStation), so a second shield or sensor station's module changes nothing. True for every other system.
     */
    readonly counts: boolean;
    /** For shields and sensors, the station whose module the ship uses; for any other system, the part itself. */
    readonly first: number;
}
