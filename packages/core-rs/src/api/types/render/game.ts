// SPDX-License-Identifier: MIT
// What the game draws of a ship and its designer doesn't (rust: render/game_models.rs, game_screens.rs, hull_states.rs).
import type { Vec3 } from '../format/binary';

/** What an alert screen shows. */
export type Alert = 'green' | 'yellow' | 'red';

/**
 * The state a ship's hull is in: at rest with its drive holding it in place, under way, in warp, in a wormhole of each
 * polarity, damaged, or with its shields up.
 */
export type ShipState = 'rest' | 'flight' | 'warp' | 'wormhole+' | 'wormhole-' | 'wormhole0' | 'damaged' | 'shields';

export type ModelKind = 'table' | 'chair' | 'consoleSeat' | 'consoleScreen' | 'largeDisplay' | 'smallDisplay';

/** A model's triangles in its own space: three corners each, clockwise seen from the front. `uv` has v up. */
export interface GameMesh {
  readonly name: ModelKind;
  readonly position: Float32Array;
  readonly normal: Float32Array;
  readonly uv: Float32Array;
}

/**
 * A model where it stands. Its ambient light is mix(ambient * floor, ambient, (n . up + 1) / 2); the suns outside reach it in
 * any room, lit by them or not.
 */
export interface PlacedModel {
  /** Its place in `meshes`. */
  readonly mesh: number;
  /** The part it stands for. */
  readonly part: number;
  readonly kind: ModelKind;
  /** 16 numbers, column by column: from the mesh's space to the ship's. */
  readonly at: readonly number[];
  /** Read with `game.picture`. */
  readonly picture: string;
  /** Where the ambient light comes from: a direction in the ship. */
  readonly up: Vec3;
  /** A display: drawn as its picture is, whatever the light. It lies in its console's face, so draw it with a depth offset. */
  readonly unlit: boolean;
  /** The group name of the room it is lit by. */
  readonly room: string;
  readonly ambient: Vec3;
}

export interface GameModels {
  readonly meshes: readonly GameMesh[];
  readonly placed: readonly PlacedModel[];
  readonly floor: number;
  /** Some model's file couldn't be read. */
  readonly missing: boolean;
}

/** The frame a surface effect shows. `lit`: mixed into the surface by its own alpha before the light falls on it, else after it. */
export interface ShownEffect {
  readonly effect: number;
  readonly file: string;
  readonly lit: boolean;
}

/**
 * The shield bubble, in the ship. Four passes add picture(uv + offset) * color * strength over everything drawn, with
 * strength = side * (the sum over x, y and z of max(0, (|n| - edge) / (1 - edge))), n being the unit direction from `center`.
 */
export interface ShieldBubble {
  readonly center: Vec3;
  readonly radii: Vec3;
  readonly position: Float32Array;
  readonly uv: Float32Array;
  readonly color: Vec3;
  readonly offsets: readonly (readonly [number, number])[];
  readonly side: number;
  readonly edge: number;
  readonly picture: string;
}

/** The engines' streaks and glows, both added to what is behind them. `size` is a light sprite's. */
export interface EngineStreaks {
  readonly position: Float32Array;
  readonly uv: Float32Array;
  readonly color: Vec3;
  readonly picture: string;
  readonly glow: readonly { readonly at: Vec3; readonly size: number; readonly color: Vec3 }[];
  readonly glowPicture: string;
}

/** RGBA, top row first. */
export interface GamePixels {
  readonly w: number;
  readonly h: number;
  readonly px: Uint8Array;
}

/** The screens with somebody aboard: the alert screens' picture by its file, the mission screens' and the consoles' lower displays'. */
export interface GameScreens {
  readonly alert: string;
  readonly mission: GamePixels | null;
  readonly lower: GamePixels | null;
}

/** A door switch in reach, and the pictures of the buttons that come up on the screen when one looks at it. */
export interface DoorButtons {
  readonly door: number;
  readonly at: Vec3;
  readonly pictures: readonly string[];
}

export interface GamePicture extends GamePixels {
  readonly repeat: boolean;
  readonly mipmaps: boolean;
}
