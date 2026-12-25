// SPDX-License-Identifier: MIT
// Lengths as the user sees and types them. The design and the file are in feet; the app shows metres by default and
// feet as a setting.
import { FLOOR_CUT_ABOVE_FT } from '@drydock-soh/core/api';
import { FEET_PER_METER } from '../shared/grid-snap';
import type { Units } from '../shared/ipc';

/** A length in feet, in the unit shown. */
export function toDisplay(ft: number, u: Units): number {
  return u === 'm' ? ft / FEET_PER_METER : ft;
}

/** `words` with each place core gives in feet, "at (x, y, z)" or "from (x, y, z) to (x, y, z)", in the window's unit, with the unit. One that names its unit already stays. */
export const placesIn = (words: string, u: Units): string =>
  words.replace(/\b(at|from|to) \((-?\d+(?:\.\d+)?), (-?\d+(?:\.\d+)?), (-?\d+(?:\.\d+)?)\)(?! (?:m|ft)\b)/g, (_, word: string, ...at: string[]) => `${word} (${at.slice(0, 3).map((v) => Number(toDisplay(Number(v), u).toFixed(2)) + 0).join(', ')}) ${u}`);

/** A length in the unit shown, in feet. */
export function fromDisplay(v: number, u: Units): number {
  return u === 'm' ? v * FEET_PER_METER : v;
}

/** A length in feet as text in the unit shown, with `digits` decimals and the unit: "2.00 m". */
export function formatLength(ft: number, u: Units, digits = 2): string {
  const shown = toDisplay(ft, u).toFixed(digits);
  // -0.001 rounds to "-0.00"; show it as 0.
  return `${Number(shown) === 0 ? (0).toFixed(digits) : shown} ${u}`;
}

// A decimal number (sign, digits, at most one point, at least one digit), then an optional unit.
const LENGTH = /^\s*([+-]?(?:\d+(?:\.\d*)?|\.\d+))\s*(m|ft)?\s*$/i;

/**
 * Typed text as a length in feet: a number in the unit shown, or in the unit typed after it ("3ft", "2 m"). Null for
 * anything else (empty, a lone sign or point, another unit, Infinity, NaN).
 */
export function parseLength(text: string, u: Units): number | null {
  const m = LENGTH.exec(text);
  if (!m) return null;
  const unit = (m[2]?.toLowerCase() as Units | undefined) ?? u;
  return fromDisplay(Number(m[1]), unit);
}

/** While standing or walking, a height cut sits at least this far over the eye, in feet (view/cut-view.ts CutView.stand). */
export const STAND_CUT_OVER_EYE_FT = 1;

/** The lengths app text names by key ({length:floorCut}), in feet: core's, and the height cut's rise while standing. */
const LENGTHS: Readonly<Record<string, number>> = { floorCut: FLOOR_CUT_ABOVE_FT, standCut: STAND_CUT_OVER_EYE_FT };

/** `text` with each {length:name} put in as that length in the unit shown, at most two decimals: "1.52 m", "5 ft". */
export function withLengths(text: string, u: Units): string {
  return text.replace(/\{length:([A-Za-z]+)\}/g, (whole, name: string) => {
    const ft = Object.hasOwn(LENGTHS, name) ? LENGTHS[name] : undefined;
    return ft === undefined ? whole : `${Number(toDisplay(ft, u).toFixed(2))} ${u}`;
  });
}
