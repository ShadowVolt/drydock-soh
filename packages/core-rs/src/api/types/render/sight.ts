// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../format/binary';
import type { DesignState } from '../geometry/state';

export interface SightOptions {
    /** The state doors and gear are in (default: as the Preview shows them). */
    state?: DesignState;
    /** Only these parts' see-through faces count as windows (default: every part's). */
    parts?: readonly number[];
    /** Lines tried for each part (default 60). */
    rays?: number;
}

export interface SightThrough {
    part: number;
    /** Whether it is a Window; a see-through Mesh or any other part otherwise. */
    isWindow: boolean;
    /** Lines from the eye to points all over it. */
    rays: number;
    /**
     * How many see out: they reach it and go on to outside the ship past nothing the eye is shown. The game draws no back
     * faces (GL_CULL_FACE, OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:15817), so an uncut skin seen from inside hides nothing.
     */
    clear: number;
    /** How many are clear both ways: past no solid face, whichever way it faces, so from outside the eye can be seen too. */
    bothWays: number;
    /** The parts that stopped lines from being clear both ways, the one that stopped most first. */
    blockedBy: number[];
    /** A point of it on a line clear both ways, or else on one that sees out. */
    at: Vec3 | null;
}

export interface SightReport {
    /** Whether any line sees out, and whether any is clear both ways. */
    outside: boolean;
    bothWays: boolean;
    /** Every part with see-through faces, those with the most clear lines first. */
    through: SightThrough[];
}

export interface ViewConeOptions {
    /** Which way the eye looks (default forward, [0, 1, 0]), and which way is up to it (default [0, 0, 1]). */
    aim?: Vec3;
    up?: Vec3;
    /** The state doors and gear are in (default: as the Preview shows them). */
    state?: DesignState;
}

export interface ViewCone {
    /** Whether the eye sees outside straight ahead. The angles are 0 when it doesn't. */
    ahead: boolean;
    /** How far off the aim the eye sees outside without a break, in whole degrees, 0 to 89 (right is the eye's own right). */
    left: number;
    right: number;
    up: number;
    down: number;
    /** The farthest off the aim it sees outside at all each way, past any bars between, in whole degrees. */
    farthest: {
        left: number;
        right: number;
        up: number;
        down: number;
    };
    /** How much of everything before the eye (the half of the sky about the aim) it sees outside through, 0 to 1. */
    share: number;
}
