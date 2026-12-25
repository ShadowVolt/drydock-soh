// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../format/binary';

export type ViewName = 'front' | 'back' | 'left' | 'right' | 'top' | 'bottom' | 'three-quarter' | 'three-quarter-rear';

/**
 * A camera of the caller's own: at `eye`, looking at `target`, with `up` (default z) up on the picture. `fovDeg` is the
 * vertical field of view in degrees, from 1 to 170 (default 70); the picture is square, so it is the horizontal one
 * too. `orthoHeight` makes the view orthographic: the feet seen from the picture's bottom edge to its top (above 0),
 * centred on `target`, looking along eye to target; `fovDeg` is then ignored.
 */
export interface CustomView {
    eye: Vec3;
    target: Vec3;
    up?: Vec3;
    fovDeg?: number;
    orthoHeight?: number;
}
