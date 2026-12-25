// SPDX-License-Identifier: MIT
// The ground's thread as the page sees it. It starts with the first world that is `planet` and ends with the run; core-rs/rust/src/preview/PLANET.md.
import { coreModule, type PreviewWorld } from '@drydock-soh/core-rs';
import type { GroundAsk, GroundSays } from '../../shared/ground-protocol';

export type TilesAsk = Omit<Extract<GroundAsk, { type: 'tiles' }>, 'type' | 'setting' | 'lowest'>;

export interface GroundPort {
  ask(of: PreviewWorld, m: TilesAsk): void;
  /** Nothing is heard from then on. Again: nothing. */
  end(): void;
}

/** `hear` is never called before it returns. A thread that can't start or stops says 'lost', once. */
export function startGround(hear: (m: GroundSays) => void): GroundPort {
  let over = false;
  const worker = new Worker(new URL('../../worker/ground-worker.ts', import.meta.url), { type: 'module', name: 'ground' });
  const end = (): void => {
    over = true;
    worker.terminate();
  };
  const take = (m: GroundSays): void => {
    if (over) return;
    if (m.type === 'lost') end();
    hear(m);
  };
  worker.addEventListener('message', (e: MessageEvent<GroundSays>) => take(e.data));
  worker.addEventListener('error', (e) => take({ type: 'lost', reason: e.message || "the ground's worker couldn't be started" }));
  worker.addEventListener('messageerror', () => take({ type: 'lost', reason: "a message of the ground's couldn't be read" }));
  worker.postMessage({ type: 'core', core: coreModule() } satisfies GroundAsk);
  return { ask: (of, m) => worker.postMessage({ type: 'tiles', ...of.made, ...m } satisfies GroundAsk), end };
}
