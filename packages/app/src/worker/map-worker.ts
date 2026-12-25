// SPDX-License-Identifier: MIT
// Makes the map of one globe, which the World Maps on a ship's walls show in Preview: some tenths of a second, which neither the page nor the ship's thread should wait for. renderer/preview/globe-maps.ts asks and ends it.
import { op, useCoreSync } from '@drydock-soh/core-rs';
import type { MapAnswer, MapAsk } from '../shared/map-protocol';

/** The worker's own global, which the page's types don't have. */
const thread = globalThis as unknown as {
  postMessage(m: MapAnswer, give: readonly ArrayBuffer[]): void;
  addEventListener(type: 'message', fn: (e: MessageEvent<MapAsk>) => void): void;
};

thread.addEventListener('message', ({ data }) => {
  try {
    useCoreSync(data.core);
    const made = op('preview.globeMap', { of: data.of });
    thread.postMessage({ made }, [made.px.buffer as ArrayBuffer]);
  } catch (e) {
    thread.postMessage({ failed: String((e as Error).stack ?? e) }, []);
  }
});
