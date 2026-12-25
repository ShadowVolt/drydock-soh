// SPDX-License-Identifier: MIT
// What the page asks of the sky's worker (src/worker/sky-worker.ts), once, and its one answer. Types only.
export type Vec3 = readonly [number, number, number];

/** A nebula's cells (worker/sky/shapes.ts nebulaVolume). */
export interface Volume {
  /** Red, green, blue and how many, a cell; x goes fastest. */
  readonly cells: Float32Array;
  /** Its corners, in sectors from the nebula's middle. */
  readonly min: Vec3;
  readonly max: Vec3;
  /** What a cell measures, and how much of what is behind the nebula it takes away. */
  readonly cell: number;
  readonly absorbs: number;
}

/** The place's number (main/sky-place.ts). */
export interface SkyAsk {
  readonly place: number;
}

/** The game's pictures the page draws with, decoded with the first row at the bottom. */
export const SKY_PICTURES = ['dot', 'smoke', 'rock', 'star', 'noise', 'sunGlow', 'sun1', 'sun2', 'sun3', 'sun4', 'sun5', 'sun6', 'sun7'] as const;
export type SkyPicture = (typeof SKY_PICTURES)[number];

export interface SkyMade {
  /** Where in the galaxy it is seen from, and how the system is turned (worker/sky/place.ts). Sectors. */
  readonly at: Vec3;
  readonly turned: Vec3;
  /** The ambient light all these stars give a ship there, 0 to 1 (place.ts starlight). */
  readonly starlight: number;
  /** Ways to the far stars, at length 1. */
  readonly far: Float32Array;
  /** The galaxy's stars, in sectors from the sector's middle. */
  readonly galaxy: Float32Array;
  /** The systems near by: the way in parsecs, and the size in pixels. */
  readonly near: Float32Array;
  readonly nebula: {
    /** shapes.ts PER_PARTICLE numbers each. */
    readonly particles: Float32Array;
    readonly volume: Volume;
    /** From the eye to its middle, in sectors. */
    readonly way: Vec3;
  } | null;
  /** The nebula's gas round the ship; null where there is none. */
  readonly gas: { readonly pattern: Uint8Array; readonly color: Vec3; /** 0 to 1. */ readonly density: number; /** Where in its pattern the ship is. */ readonly offset: Vec3 } | null;
  /** The four pictures of the sun's corona. */
  readonly corona: readonly SkyPicture[];
  readonly pictures: Readonly<Record<SkyPicture, ImageBitmap>>;
}
export type SkyAnswer = { readonly made: SkyMade } | { readonly failed: string };
