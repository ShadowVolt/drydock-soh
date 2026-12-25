// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../format/binary';

/** A point on a picture: [right, up] feet from its centre. */
export type Vec2 = readonly [number, number];

/**
 * Strokes drawn over a reference picture or in the view, as Blender's annotation layers: `on` a picture (by its id),
 * its strokes in the picture's own frame in feet, or 'world', its strokes in world feet. Hidden sketches aren't drawn;
 * a locked one keeps its strokes until it is unlocked.
 */
export interface Sketch {
    /** 'sketch-1', 'sketch-2', ...: unique in the file; a new one takes one above the highest (newSketchId). */
    readonly id: string;
    readonly on: {
        readonly reference: string;
    } | 'world';
    /** Each stroke two or more points: [right, up] on a picture, [x, y, z] in the world. */
    readonly strokes: readonly (readonly Vec2[] | readonly Vec3[])[];
    readonly hidden: boolean;
    readonly locked: boolean;
}
