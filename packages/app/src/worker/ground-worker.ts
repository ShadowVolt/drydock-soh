// SPDX-License-Identifier: MIT
// The ground's thread: tiles for the page, one ask at a time, from a core of its own (shared/ground-protocol.ts says why). renderer/preview/ground-link.ts starts and ends it. A file of the build like Preview's own worker.
import { op, useCoreSync } from '@drydock-soh/core-rs';
import type { GroundAsk, GroundSays } from '../shared/ground-protocol';

/** The worker's own global, which the page's types don't have. */
const thread = globalThis as unknown as {
  postMessage(m: GroundSays, transfer: readonly ArrayBuffer[]): void;
  addEventListener(type: 'message', fn: (e: MessageEvent<GroundAsk>) => void): void;
};

thread.addEventListener('message', ({ data }) => {
  if (data.type === 'core') return useCoreSync(data.core);
  const { ask, setting, lowest, eye, have, most } = data;
  try {
    const ground = op('preview.tiles', { setting, lowest, eye, have, most });
    // They were copied out of the core's memory for this answer, so they can go over whole.
    const give = Object.values(ground).filter((x) => ArrayBuffer.isView(x)).map((x) => x.buffer as ArrayBuffer);
    thread.postMessage({ type: 'tiles', ask, ground }, [...new Set(give)]);
  } catch (e) {
    thread.postMessage({ type: 'lost', reason: e instanceof Error ? e.message : String(e) }, []);
  }
});
