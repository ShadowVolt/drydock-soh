// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** What the report's example round does: one round (min to max hp), and everything the bay fires at once (allMin to allMax). */
export interface DamageRange {
    readonly name: string;
    readonly min: number;
    readonly max: number;
    /** Meters, or null for a round without a blast. */
    readonly radiusM: number | null;
    readonly allMin: number;
    readonly allMax: number;
}

export interface BayFigures {
    readonly part: number;
    readonly module: number;
    /** Barrels, projectors, racks or launchers; 0 for a harvester, a tractor beam and a bay of 0 m³. */
    readonly count: number;
    readonly rangeM: number;
    /** Full-power shots one full capacitor gives; null where the report gives none. */
    readonly shots: number | null;
    readonly rounds: readonly DamageRange[];
    readonly harvest?: {
        readonly units: number;
        readonly atM: number;
    };
    readonly tractor?: {
        readonly forceMs2: number;
    };
}

export interface CombatValues {
    /** 0 to 10. */
    readonly armorLevel: number;
    /** The share of each hit the armor absorbs: 1 is all of it. */
    readonly absorb: number;
    /** Hit points the armor takes off what is left. */
    readonly block: number;
    /** Framework volume over hull volume, 0 to 1. */
    readonly frameworkShare: number;
    readonly hits: Readonly<Record<'total' | 'structure' | 'framework' | 'fuel' | 'hold' | 'hull' | 'equipment' | 'capacitor' | 'command' | 'ftl' | 'lifeSupport' | 'maneuver' | 'medical' | 'powerPlant' | 'sensor' | 'shield' | 'launcher' | 'runway' | 'transporter' | 'turret' | 'weapon', number>>;
    /** Hit points each of the six sides absorbs; null without shields. */
    readonly shieldPerSide: number | null;
    /** Parsecs; null without sensors. */
    readonly warpSignaturePc: number | null;
    /** Whole seconds, idling with the shields up; null when the plant has nothing to spare. */
    readonly capacitorFillSec: number | null;
    readonly teu: number;
    readonly cryoBerths: number;
    readonly bays: readonly BayFigures[];
    /** rangeM isn't in the game's report. */
    readonly turrets: readonly {
        readonly part: number;
        readonly module: number;
        readonly rangeM: number;
        readonly rounds: readonly DamageRange[];
    }[];
    /**
     * The figures that could not be computed, which read 0 or null above: a field's name, 'hits.<name>', 'bays.<part>',
     * 'bays.<part>.tractor' or 'turrets.<part>'. hullGap and moduleGap say why.
     */
    readonly notComputed: readonly string[];
}
