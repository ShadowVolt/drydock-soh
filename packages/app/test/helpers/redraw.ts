// SPDX-License-Identifier: MIT
// For tests that give a scene a design with no host: the change record the worker would send with it, asked of the core.
import { EMPTY_COMPANION } from '@drydock-soh/core/api';
import type * as api from '@drydock-soh/core/api';
import { op, type ChangeRecord } from '@drydock-soh/core-rs';
import type { ShipScene } from '../../src/renderer/view/ship-scene';

/** Every bit of PART_CHANGED: a part here counts as changed in all of it. */
const ALL = 63;

/** What differs between `was` and `now`. */
export function recordOf(was: api.Design, now: api.Design): ChangeRecord {
  const b = op('tools.between', { before: { design: was, companion: EMPTY_COMPANION }, after: { design: now, companion: EMPTY_COMPANION } });
  return {
    how: 'step', who: 0,
    added: Uint32Array.from(b.added), removed: Uint32Array.from(b.removed), changed: Uint32Array.from(b.changed), what: new Uint8Array(b.changed.length).fill(ALL),
    head: { name: b.head.includes('name'), images: b.head.includes('palette'), properties: b.head.includes('props') },
    companion: [], notes: [], warnings: [], overlays: null,
  };
}

/** Brings `s` up to `now` as a step does. */
export const redraw = (s: ShipScene, now: api.Design): { rebuilt: number[]; removed: number[] } => s.applyChange(now, recordOf((s as unknown as { design: api.Design }).design, now));
