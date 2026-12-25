// SPDX-License-Identifier: MIT
// A turret's map of blocked shots (api.turretSweepSteps), in a thread of its own (doc-worker.ts): the fine map can take
// seconds and a step of it can't be interrupted, so it is stopped by ending the thread, as a walked space's fit is
// (fit-run.ts). The page asked about one state of the ship; the states are named there and made here.
import * as api from '@drydock-soh/core/api';
import type { SweepStateName } from '../shared/doc-protocol';

/** The design's file, not packed, the turret and the state: what crosses to the thread. */
export interface SweepRunAsk {
  readonly bytes: Uint8Array;
  readonly part: number;
  readonly state: SweepStateName;
}
export type SweepSaid =
  | { readonly type: 'coarse'; readonly sweep: api.TurretSweep }
  | { readonly type: 'end'; readonly answer: { readonly ok: true; readonly sweep: api.TurretSweep } | { readonly ok: false; readonly refused: string } };

/** The state turretSweep is given: left out, it is flight with gear up and doors shut (api.FLIGHT_STATE has them open). */
export function sweepState(name: SweepStateName): api.DesignState | undefined {
  if (name === 'landed') return api.LANDED_STATE;
  return name === 'stored' ? { doors: 'stored', gear: 'stored', canUnlockDoors: true } : undefined;
}

/** A map with arrays that own their whole buffers, so that posting it copies no more than it holds. */
const owned = (s: api.TurretSweep): api.TurretSweep => ({ ...s, cells: s.cells.slice(), parts: s.parts.slice(), far: s.far.slice() });

/** The sweep in that thread: the coarse map goes to `say` when it is there, the end last. */
export function sweepApart(ask: SweepRunAsk, say: (s: SweepSaid) => void): void {
  try {
    const steps = api.turretSweepSteps(api.loadDesign(ask.bytes), ask.part, sweepState(ask.state));
    for (;;) {
      const s = steps.next();
      if (s.done) return say({ type: 'end', answer: { ok: true, sweep: owned(s.value) } });
      say({ type: 'coarse', sweep: owned(s.value) });
    }
  } catch (e) {
    say({ type: 'end', answer: { ok: false, refused: (e instanceof Error ? e.message : String(e)) || 'unknown error' } });
  }
}
