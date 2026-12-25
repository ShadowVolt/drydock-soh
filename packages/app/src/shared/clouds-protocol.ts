// SPDX-License-Identifier: MIT
// What the page asks of the clouds' thread (src/worker/clouds-worker.ts), once, and its one answer. Types only.
import type { PreviewWeather } from '@drydock-soh/core-rs';
import type { MapLevel } from './weather-map';

/** `globes`: so many the world has. The core comes as the page compiled it. */
export interface CloudsAsk {
  readonly core: WebAssembly.Module;
  readonly globes: number;
}

/** `map`: as the card has it (weather-map.ts); made in the page where it is left out. */
export type Weathered = PreviewWeather & { readonly map?: readonly MapLevel[] };

export interface CloudsMade {
  /** By the globe's place in `PreviewWorld.globes`; null for one without clouds. */
  readonly weather: readonly (Weathered | null)[];
  /** `preview.cloudNoise`. */
  readonly cloud: Uint8Array;
  readonly blue: Uint8Array;
}
export type CloudsAnswer = { readonly made: CloudsMade } | { readonly failed: string };
