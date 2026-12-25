// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../format/binary';

/**
 * A leaf's own frame. `n` is across the leaf (toward its front), `t` along its width (the right as seen from the
 * front), `up` along its height; `center` is the middle of its extents along the three, and `width`, `height` and
 * `thick` those extents. A level leaf (a floor or ceiling hatch) has `n` up and `t` along its longer side.
 */
export interface LeafFrame {
    center: Vec3;
    n: Vec3;
    t: Vec3;
    up: Vec3;
    width: number;
    height: number;
    thick: number;
    level: boolean;
}
