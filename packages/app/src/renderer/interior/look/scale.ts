// SPDX-License-Identifier: MIT
// The step that Snap, the grid and the reach of what catches go by, so that a cupboard and a colony are drawn with the same hand.
import type { Units } from '../../../shared/ipc';
import { FEET_PER_METER } from '../../../shared/grid-snap';

const STEPS_FT = [0.5, 1, 5, 10, 50, 100, 500] as const;
/** A step is at least about this wide on the screen. */
const STEP_PX = 12;

/** The step for a view in which a pixel is this many feet: the least that is wide enough to be told from its neighbors. */
export function stepFor(ftPerPx: number): number {
  return STEPS_FT.find((ft) => ft >= ftPerPx * STEP_PX) ?? STEPS_FT.at(-1)!;
}

/** The same in the window's unit, in feet: with meters shown it is a round number of meters. */
export function stepIn(ftPerPx: number, u: Units): number {
  return u === 'm' ? stepFor(ftPerPx / FEET_PER_METER) * FEET_PER_METER : stepFor(ftPerPx);
}
