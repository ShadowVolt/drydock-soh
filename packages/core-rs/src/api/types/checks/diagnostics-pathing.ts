// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../format/binary';
import type { PathBlock } from '../geometry/movement';
import type { LiftStop } from '../geometry/paths';

/** How a leg of a route was walked: see RouteLeg. */
export type RouteLegKind = 'direct' | 'to-network' | 'walk' | 'ladder' | 'lift' | 'around-hull' | 'from-network';

/**
 * One leg of a route, from the point before (or the start) to the next point. `kind`: the straight line to the target
 * when nothing blocks it ('direct'), the straight walk to the network's first node ('to-network', also the walk from
 * outside to a hull exit), a walk path, ladder path or lift segment of the network (with `partId` the path or the lift),
 * a step round the hull, or the walk off the network to the target. `climbFt` is the rise in z (negative going down).
 */
export interface RouteLeg {
    readonly from: Vec3;
    readonly to: Vec3;
    readonly kind: RouteLegKind;
    readonly partId: number | null;
    readonly lengthFt: number;
    readonly climbFt: number;
}

/** Why route gave up (see explainRoute), with the facts in `text`. */
export type RouteFailure = {
    readonly reason: 'no-path-end-in-sight';
    readonly end: 'from' | 'to';
    readonly tried: readonly {
        readonly node: number;
        readonly at: Vec3;
        readonly blockedBy: PathBlock | null;
    }[];
    readonly text: string;
} | {
    readonly reason: 'no-hull-exit';
    readonly text: string;
} | {
    readonly reason: 'separate-pieces';
    readonly fromPiece: number;
    readonly toPiece: number;
    readonly gap: {
        readonly a: Vec3;
        readonly b: Vec3;
        readonly lengthFt: number;
    };
    readonly switchedOff: readonly {
        readonly partId: number;
        readonly tiedTo: {
            readonly partId: number;
            readonly state: number;
        };
    }[];
    readonly droppedStops: readonly LiftStop[];
    readonly text: string;
};

/** A route with its legs, and why it fails when it does (see explainRoute). */
export interface RouteExplanation {
    readonly ok: boolean;
    readonly points: Vec3[];
    readonly legs: readonly RouteLeg[];
    readonly fromInside: boolean;
    readonly toInside: boolean;
    readonly fromNode: number | null;
    readonly toNode: number | null;
    readonly failure: RouteFailure | null;
}
