// SPDX-License-Identifier: MIT
// The words for a part's live symmetry in the tools' answers.
import type { Companion } from '@drydock-soh/core/api';

type Live = Companion['symmetry'][string];

/**
 * A part's live symmetry in words, in feet as every other number the tools give: "x = 0 ft, +x kept". (Core's
 * liveSymmetryText, which the app shows, gives the plane in metres.)
 */
export function liveSymmetryFeet(s: Live): string {
  return `${planeFeet(s)}, ${halfName(s, s.keep)} kept`;
}

/** A part's plane in words, in feet: "x = 0 ft". */
export function planeFeet(s: Pick<Live, 'axis' | 'at'>): string {
  const at = Math.round(s.at * 100) / 100;
  return `${s.axis} = ${at === 0 ? 0 : at} ft`;
}

/** '+x' or '-x': one half of a part with live symmetry. */
export const halfName = (s: Live, side: 'positive' | 'negative'): string => `${side === 'positive' ? '+' : '-'}${s.axis}`;
