// SPDX-License-Identifier: MIT
// How Play starts: where the ship is and where one stands (Settings.playStart), as the user chose them last.
import type { PreviewSetting } from '@drydock-soh/core-rs';

export const PLAY_SETTINGS: readonly PreviewSetting[] = Object.freeze(['space', 'ground', 'air', 'water']);
/** 'aboard': in the room the view is in or looks into, else at a station or in the first room. 'outside': beside the ship. 'view': where the view is. */
export type PlayStands = 'aboard' | 'outside' | 'view';
export const PLAY_STANDS: readonly PlayStands[] = Object.freeze(['aboard', 'outside', 'view']);

export interface PlayStart {
  readonly setting: PreviewSetting;
  readonly stands: PlayStands;
}

/** In space, as the game's designer shows a ship, and aboard: from most views of a ship one would begin adrift beside it. */
export const DEFAULT_PLAY_START: PlayStart = Object.freeze({ setting: 'space', stands: 'aboard' });

/** `v` as a start; what it lacks or has wrong is the default's. */
export function playStartOf(v: unknown): PlayStart {
  const o = typeof v === 'object' && v !== null ? (v as Partial<Record<keyof PlayStart, unknown>>) : {};
  return {
    setting: PLAY_SETTINGS.find((s) => s === o.setting) ?? DEFAULT_PLAY_START.setting,
    stands: PLAY_STANDS.find((s) => s === o.stands) ?? DEFAULT_PLAY_START.stands,
  };
}
