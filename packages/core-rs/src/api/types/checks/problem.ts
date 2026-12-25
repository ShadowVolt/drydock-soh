// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../format/binary';
import type { CompressedSizeCheck } from './blueprint-v2';
import type { CalculatedValues } from './calc';
import type { ShipReport } from './report';
import type { IgnoreMark } from '../companion';

export type Severity = 'error' | 'warning' | 'note';

export interface Problem {
    id: string;
    severity: Severity;
    blocksFinalize: boolean;
    source: 'game' | 'designer';
    shownByGame: boolean;
    title: string;
    detail: string;
    fix: string;
    parts: number[];
    points?: Vec3[];
    /** The repair for this kind of problem; it may refuse in a given design. */
    repair?: string;
    /** What it does to the ship, where the check measured it. problemCauses knows it for every problem. */
    weight?: Weight;
    /** How far, deep, wide or high it is, in feet, where that is worth a word. */
    far?: number;
}

/** What a finding does to the ship, the worst first: the game won't finalize it; something doesn't work in play; it only shows; nobody would notice. */
export type Weight = 'stops' | 'breaks' | 'shows' | 'detail';
/** What a cause is about. */
export type CauseTopic = 'size' | 'hull' | 'systems' | 'rooms' | 'doors' | 'crew' | 'gear' | 'turrets' | 'look';

/** One line of what is wrong with a ship, for all the problems that come from one cause. */
export interface ProblemCause {
    /** The problem id it is named by. A cause and its details can have the same id; the weight tells them apart. */
    id: string;
    weight: Weight;
    topic: CauseTopic;
    /** Where one works on it. */
    area: 'shape' | 'rooms' | 'look' | 'systems';
    /** The problems it stands for, by their places in the list given, the worst first. */
    problems: number[];
    /** The names of the rooms it is in. */
    rooms: string[];
    parts: number[];
    points: Vec3[];
    /** The largest distance its problems measured, in feet; null when none did. */
    far: number | null;
    /** The repair, or for the interior's checks the edit, that mends it, and whether that is all there is to mend; null for none. */
    mend: { name: string; all: boolean } | null;
    /** The marks to ignore it with (setIgnored). */
    ignore: {
        /** For the whole kind, a mark for each check that found something of it; none when the cause stops the ship. */
        all: IgnoreMark[];
        /** For each of `problems` alone, null for one that stops the ship. A mark's count tells how many problems are the same place and go together. */
        each: (IgnoreMark | null)[];
    };
}

/** Something the user ignores that is there now. */
export interface IgnoredCause {
    /** What it is, as a cause of its own; its marks to ignore are empty. */
    cause: ProblemCause;
    /** Whether the kind is ignored, or this place alone. */
    kind: boolean;
    /** How many of its problems are details, which the list counts apart from the rest. */
    details: number;
    /** The marks to take off (setIgnored) to have it shown again. */
    marks: IgnoreMark[];
}

export interface ProblemCauses {
    /** What stops the ship, then what breaks in play, then what only shows; the details last. Nothing the user ignores. */
    causes: ProblemCause[];
    /** What the user ignores, a kind as one and a place as one, in the same order. */
    ignored: IgnoredCause[];
    /** What the ship has with nothing to say about it. */
    fine: CauseTopic[];
}

export interface NotCheckable {
    id: string;
    reason: string;
    /** True when the check, had it run, could raise a problem that blocks finalize. */
    blocksFinalize: boolean;
}

export interface CheckResult {
    problems: Problem[];
    report: ShipReport | null;
    calculated: CalculatedValues | null;
    notCheckable: NotCheckable[];
    /** True when a problem found here blocks finalize. */
    finalizeBlocked: boolean;
    /**
     * True when every check that can block finalize ran. When false, "not blocked" only means not blocked by the
     * checks that ran: some in notCheckable (those with blocksFinalize) could still block.
     */
    complete: boolean;
    /**
     * The design's memory as the size checks estimate it (checks/ship-systems.ts, estimateMemoryUsage: bytes, null when
     * the design can't be written or a part doesn't decode) and the game's limit (MAX_MEMORY_BYTES). Null where there is
     * no ship report (a building, or properties that can't be read).
     */
    memory: {
        bytes: number | null;
        limit: number;
    } | null;
    /**
     * The game's compressed-size check as the size checks made it (checks/blueprint-v2.ts, compressedSizeCheck as an
     * exact-zstd client, its old figure from the check's compressor). Null where there is no ship report, or the design
     * can't be written. The page reads it here (memoryBreakdown takes it): the check runs zstd, which never runs there.
     */
    compressed: CompressedSizeCheck | null;
}
