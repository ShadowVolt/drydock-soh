// SPDX-License-Identifier: MIT
// How large the players are that the ship is for (the record's `players`, core's interior/players.rs), by the height of their eyes, as the game's character screen gives it. What the
// tab's tools begin with is sized by it: widths by the players' own size, heights by the largest there are. Nothing is refused for it.
import { DEFAULT_SETTINGS } from '../../shared/ipc';

type Host = { readonly companion: { readonly rooms?: { readonly players?: { readonly eyeFt: number; readonly largestEyeFt?: number } } | null | undefined } };
type On = { host(): Host };

/** The default human's, and what the game allows. */
export const HUMAN_EYE_FT = DEFAULT_SETTINGS.eyeHeightFt;
export const PLAYER_EYES_FT = [0.5, 7.5] as const;

export const playersOf = (d: On): NonNullable<NonNullable<Host['companion']['rooms']>['players']> | null => d.host().companion.rooms?.players ?? null;
/** Their size beside the default human's, which is 1. */
export const playerSize = (d: On): number => (playersOf(d)?.eyeFt ?? HUMAN_EYE_FT) / HUMAN_EYE_FT;
/** The same of the largest. */
export const largestSize = (d: On): number => {
  const p = playersOf(d);
  return (p?.largestEyeFt ?? p?.eyeFt ?? HUMAN_EYE_FT) / HUMAN_EYE_FT;
};

/**
 * The sizes a tool begins with, which it keeps from one use to the next: `fit` makes them those of the ship's players, from whomever they were for before.
 * `wide` and `high` say which of them go by the players' own size and which by the largest.
 */
export class FittedSizes<K extends string | number> {
  private size = 1;
  private largest = 1;
  constructor(private readonly of: Record<K, number>, private readonly wide: readonly K[], private readonly high: readonly K[]) {}
  fit(d: On): void {
    const [size, largest] = [playerSize(d), largestSize(d)];
    if (size !== this.size) for (const k of this.wide) this.of[k] *= size / this.size;
    if (largest !== this.largest) for (const k of this.high) this.of[k] *= largest / this.largest;
    [this.size, this.largest] = [size, largest];
  }
}
