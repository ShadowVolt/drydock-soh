// SPDX-License-Identifier: MIT
// What Play starts with. The start itself is the app's setting, so that it begins as last time in every window; the enemy is this
// tab's, as its file was read into this page, and is there again at each start until the user takes it away.
//
// Prior art: Unreal's Play button, which starts at once with the last mode, and the arrow beside it with the modes and the place to spawn.
import type * as api from '@drydock-soh/core/api';
import type { PreviewBehaves } from '@drydock-soh/core-rs';
import type { PlayStart } from '../../shared/play-start';
import type { PreviewEntry } from '../../shared/preview-protocol';

/** Another ship to have there from the start. */
export interface ChosenEnemy {
  readonly name: string;
  readonly bytes: Uint8Array;
  readonly behaves: PreviewBehaves;
  /** Of all its parts; null for the design's own. */
  readonly quality: number | null;
  readonly rangeM: number;
}

/** What a target can do, the one that is chosen at first ahead. */
export const BEHAVES: readonly PreviewBehaves[] = ['fightsOn', 'attacks', 'firesBack', 'standsStill'];
/** Ranges to choose from, in meters. A turret's beam reaches some 1 to 3 km, a bay's some 30 to 80 km. */
export const RANGES_M: readonly number[] = [100, 250, 500, 750, 1_000, 1_500, 2_000, 3_000, 5_000, 7_500, 10_000, 15_000, 20_000, 30_000, 40_000, 50_000, 65_000, 80_000];
export const FIRST_RANGE_M = 1_000;
/** null: the design's own. */
export const QUALITIES: readonly (number | null)[] = [null, 1, 25, 50, 75, 100, 125, 150, 175, 200, 225, 250, 255];

export class StartChoices {
  enemy: ChosenEnemy | null = null;
  constructor(
    private readonly read: () => PlayStart,
    private readonly save: (start: PlayStart) => void,
  ) {}

  /** The choice made here last, until the setting comes back with it. */
  private own: PlayStart | null = null;
  private seen: PlayStart | null = null;

  get now(): PlayStart {
    const saved = this.read();
    if (saved !== this.seen) {
      this.seen = saved;
      this.own = null;
    }
    return this.own ?? saved;
  }

  set(patch: Partial<PlayStart>): void {
    const was = this.now;
    const next = { ...was, ...patch };
    if (next.setting === was.setting && next.stands === was.stands) return;
    this.own = next;
    this.save(next);
  }
}

/** How far from the ship's side one stands who begins beside it, in feet: so much, and more by a share of its size. */
const BESIDE_FT = 20;
const BESIDE_SHARE = 0.5;
/** And at the most, or a large ship would be minutes away. */
const BESIDE_MOST_FT = 150;
/** How high the eyes are over the lowest of the ship. */
const EYES_FT = 6;

/** A place beside the ship (`box`), on the side the view looks from (`toward`, the way it looks), facing it. `low`: at the height of one who stands under it, else level with its middle. */
export function besideShip(box: { readonly min: api.Vec3; readonly max: api.Vec3 }, toward: api.Vec3, low: boolean): PreviewEntry {
  const flat = Math.hypot(toward[0], toward[1]);
  // A view straight down or up has no side: from ahead of the bow, which is along y.
  const way: api.Vec3 = flat > 1e-3 ? [toward[0] / flat, toward[1] / flat, 0] : [0, -1, 0];
  const middle = [0, 1, 2].map((k) => (box.min[k]! + box.max[k]!) / 2);
  const size = [0, 1, 2].map((k) => box.max[k]! - box.min[k]!);
  // How far the box reaches from its middle along the way.
  const reach = (Math.abs(way[0]) * size[0]! + Math.abs(way[1]) * size[1]!) / 2;
  const away = reach + Math.min(BESIDE_MOST_FT, BESIDE_FT + BESIDE_SHARE * Math.max(...size));
  const z = low ? box.min[2] + EYES_FT : middle[2]!;
  return { eye: [middle[0]! - way[0] * away, middle[1]! - way[1] * away, z], toward: way, lookedAt: null, aboard: false };
}
