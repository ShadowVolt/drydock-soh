// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../format/binary';

/** A place where path segments meet: segment ends within FUZZ of each other on every axis. */
export interface PathNode {
    /** Its index in the graph's nodes. */
    readonly id: number;
    /** The first segment end (in segment order) that made the node. */
    readonly at: Vec3;
    /** The graph's segments (indices) with an end at this node. */
    readonly segments: readonly number[];
}

/** One path segment of the network. */
export interface PathSegment {
    /** The walk or ladder path (73, 74), or the lift (9) for a segment between two of its stops. */
    readonly partId: number;
    /** Node indices of the segment's first and second end (Loc1, Loc2). */
    readonly a: number;
    readonly b: number;
    /** A ladder path (IsLadderPath, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:12302). */
    readonly ladder: boolean;
    /** The part and state the path is tied to (AssociatedPartId / AssociatedPartState); null when it isn't tied. */
    readonly assoc: {
        readonly partId: number;
        readonly state: number;
    } | null;
}

/** A design's path network in a state (see pathGraph). Deep-frozen. */
export interface PathGraph {
    readonly nodes: readonly PathNode[];
    readonly segments: readonly PathSegment[];
}

/** A lift stop and whether AuScLift::Finalize linked it (see liftStops). */
export interface LiftStop {
    readonly liftId: number;
    readonly stop: string;
    readonly linked: boolean;
    /** Why the stop was dropped: no door named after it, or no path tied to that door's Open state ending in the lift. */
    readonly reason: 'no-door' | 'no-open-path-into-lift' | null;
}
