// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Frame } from './frames';
import type { ProfileSpec } from './profiles';

/**
 * A raised plate on a host's skin. `outline` is in the frame's (u, v) and is projected along -(u x v) onto the host.
 * `lift` is the plate's height above the skin, `sink` how deep its base goes below it (`lift` by default). A `plate`
 * (the default) has walls rising at `chamferDeg` (45 by default, up to 90 for upright walls) to a top inset by
 * lift / tan(chamferDeg); a `block` has upright walls to lift - chamfer and a top chamfer of `chamfer` (lift / 4 by
 * default), so its top is inset by `chamfer`. Feet and degrees.
 */
export interface PlateSpec {
    outline: ProfileSpec;
    frame: Frame;
    lift: number;
    sink?: number;
    chamferDeg?: number;
    chamfer?: number;
    kind?: 'plate' | 'block';
}
