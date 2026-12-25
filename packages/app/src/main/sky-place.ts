// SPDX-License-Identifier: MIT
// The place of the galaxy that Preview's space shows, as the number of a lot (worker/sky/place.ts placeOf). The game's designer draws a new one each
// time it starts and stays there, and so does Drydock: every tab has the same, until the app is closed.
import { randomInt } from 'node:crypto';

/** What a test's app gets: a place at the edge of a nebula, which has everything there is to draw. */
const FOR_TESTS = 104;

/** DRYDOCK_SKY names a place, for a test or a picture; else the fixed one under DRYDOCK_TEST_HOOKS=1, else one by lot. */
export function skyPlace(env: Readonly<Record<string, string | undefined>>, lot: () => number = () => randomInt(2 ** 32)): number {
  const named = env['DRYDOCK_SKY'];
  if (named !== undefined && /^\d{1,9}$/.test(named)) return Number(named);
  return env['DRYDOCK_TEST_HOOKS'] === '1' ? FOR_TESTS : lot();
}
