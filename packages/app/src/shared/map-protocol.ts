// SPDX-License-Identifier: MIT
// What the page asks of a map's thread (src/worker/map-worker.ts), once, and its one answer. Types only.
import type { Ops } from '@drydock-soh/core-rs';

export type GlobeMap = Ops['preview.globeMap']['answer'];
/** `of`: a globe's place in `PreviewWorld.globes`. The core comes as the page compiled it. */
export interface MapAsk {
  readonly core: WebAssembly.Module;
  readonly of: number;
}
export type MapAnswer = { readonly made: GlobeMap } | { readonly failed: string };
