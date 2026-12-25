// SPDX-License-Identifier: MIT
// The ship as the game lights and draws it, for the app's look "As in game" (rust: api/ops/look.rs). packages/core never had these.
import type { Vec3 } from '../format/binary';

/**
 * A light that parts are lit by. The ambient comes from the ship's up: ambient * (n . z + 1) / 2. `suns`: the designer's three suns
 * (editLights) reach it. `lamp`: the ship's own light does. `glow` is added over the lit color: a window's, by its room, and a lens's.
 */
export interface ShipLight {
  readonly ambient: Vec3;
  readonly suns: boolean;
  readonly lamp: boolean;
  readonly glow: Vec3;
}

/** The ship's own light. It falls as 1 / (kL d + kQ d²), within a cone when either cosine is over -1. */
export interface ShipLamp {
  readonly at: Vec3;
  readonly color: Vec3;
  readonly kL: number;
  readonly kQ: number;
  readonly cosInner: number;
  readonly cosOuter: number;
  readonly toward: Vec3;
}

/** A light added to what is behind it, `size / (0.2 (z + 3))` pixels wide in a window 1440 pixels tall that sees 60 degrees. */
export interface LightSprite {
  readonly at: Vec3;
  readonly size: number;
  readonly color: Vec3;
  readonly file: string;
}

/** A light outside the ship that a switch at the helm lights: the headlight, the navigation lights or the strobes. */
export interface LampSprite extends LightSprite {
  readonly of: 'head' | 'navigation' | 'strobe';
}

/** A rotating beacon: two beams opposite each other that go round `axis`, of length 1, once a second. */
export interface Beacon {
  readonly at: Vec3;
  readonly axis: Vec3;
  readonly color: Vec3;
}

/** The ship's lamps outside, each as it is when lit. Which are, a running ship says (PreviewShows.lights). */
export interface ShipLamps {
  readonly sprites: readonly LampSprite[];
  readonly beacons: readonly Beacon[];
}

export interface ShipLook {
  readonly lights: readonly ShipLight[];
  /** Every part a ship shows, in file order; one that isn't here isn't seen. Doors and landing gear are as they are stored. */
  readonly parts: Uint32Array;
  /** By place in `parts`, its light for an eye that is in no room, by place in `lights`. */
  readonly outside: Uint32Array;
  /** The same for an eye in a room (lookAboard). */
  readonly aboard: Uint32Array;
  readonly lamp: ShipLamp;
  /** The parts that show a picture of their own, by its key. `live`: a screen that shows something else with somebody aboard (gameScreens). */
  readonly pictures: readonly { readonly part: number; readonly key: string; readonly live: 'alert' | 'mission' | null }[];
  /** The parts to draw by lookPart: drawPart has them as the designer draws them. */
  readonly other: Uint32Array;
  /** The lamps' glow, and the engines' (`particle.bmp`) of a ship that idles. */
  readonly sprites: readonly LightSprite[];
}

/** RGBA, top row first. */
export interface ShipPicture {
  readonly key: string;
  readonly w: number;
  readonly h: number;
  readonly px: Uint8Array;
  readonly wrapU: 'repeat' | 'clamp';
  readonly wrapV: 'repeat' | 'clamp';
  readonly mipmaps: boolean;
}
