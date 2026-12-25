// SPDX-License-Identifier: MIT
// The one grid and snap setting: the drawn grid's size and the step a move snaps by, in feet whatever the unit shown.
// Null in the settings means the unit's default: meters 1 m and 0.5 m, feet 1 ft and 1 ft. Rotation's 15 degrees and
// scale's steps are not lengths and stay as they are.
import type { Units } from './ipc';

/** Feet in a meter, as core has it (format/units.ts); a test holds the two equal, as shared code reaches no core. */
export const FEET_PER_METER = 3.28083989501312;

export interface GridSnap {
  /** The drawn grid's line spacing, and where points put on the ground land. */
  readonly gridFt: number;
  /** The step a move snaps by (G, the handles, the plane gizmo). */
  readonly snapFt: number;
}

/** The least and the greatest value of each, in feet: grid 0.1 m to 100 m, snap 1 mm to 100 m. */
export const GRID_LIMITS_FT: { readonly grid: readonly [number, number]; readonly snap: readonly [number, number] } = {
  grid: [0.1 * FEET_PER_METER, 100 * FEET_PER_METER],
  snap: [0.001 * FEET_PER_METER, 100 * FEET_PER_METER],
};

/** The grid size and snap step now: the user's values, else the unit's defaults. */
export function gridSnapOf(s: { units: Units; grid: { sizeFt: number | null; snapFt: number | null } }): GridSnap {
  const metric = s.units === 'm';
  return {
    gridFt: s.grid.sizeFt ?? (metric ? FEET_PER_METER : 1),
    snapFt: s.grid.snapFt ?? (metric ? 0.5 * FEET_PER_METER : 1),
  };
}

/** `v` at the nearest multiple of `stepFt`, never -0. */
export function snapTo(v: number, stepFt: number): number {
  const r = Math.round(v / stepFt) * stepFt;
  return r === 0 ? 0 : r;
}

/**
 * A limit in feet as text in `units`, to three significant digits and rounded inward (the low end up, the high end
 * down), so typing the shown number is always accepted.
 */
export function shownLimit(ft: number, units: Units, end: 'low' | 'high'): string {
  const v = units === 'm' ? ft / FEET_PER_METER : ft;
  const unit = 10 ** (Math.floor(Math.log10(v)) - 2);
  const k = Number((v / unit).toFixed(6)); // 0.1 m is not 100.00000000000001 units
  return String(Number(((end === 'low' ? Math.ceil(k) : Math.floor(k)) * unit).toPrecision(3)));
}
