// SPDX-License-Identifier: MIT
// The maps of the globes, for the World Maps on a ship's walls (core-rs/rust/src/preview/globe_map.rs): each made once, by a thread that ends with it, when a ship with such a display first comes into the globe's zone.
import { coreModule } from '@drydock-soh/core-rs';
import type { GlobeMap, MapAnswer, MapAsk } from '../../shared/map-protocol';

/** Kept for the page: Preview ends and begins again with the same globes. Half a megabyte each. */
const kept = new Map<number, Promise<GlobeMap>>();

function ask(of: number): Promise<GlobeMap> {
  return new Promise((made, failed) => {
    const worker = new Worker(new URL('../../worker/map-worker.ts', import.meta.url), { type: 'module', name: 'map' });
    const end = (say: () => void): void => {
      worker.terminate();
      say();
    };
    worker.addEventListener('message', ({ data }: MessageEvent<MapAnswer>) => end(() => ('made' in data ? made(data.made) : failed(new Error(data.failed)))));
    worker.addEventListener('error', (e) => end(() => failed(new Error(e.message || "the map's worker couldn't be started"))));
    worker.postMessage({ core: coreModule(), of } satisfies MapAsk);
  });
}

/** The map of the globe at place `of`. One that couldn't be made is tried again by the next run. */
export function globeMap(of: number): Promise<GlobeMap> {
  let map = kept.get(of);
  if (!map) {
    map = ask(of);
    kept.set(of, map);
    map.catch(() => kept.delete(of));
  }
  return map;
}
