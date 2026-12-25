// SPDX-License-Identifier: MIT
// Another ship as Preview draws it beside the running one (worker/ship-picture.ts makes it, renderer/preview/other-ship.ts draws it). It is made once, off the page, and nothing in it can be edited or picked: all faces of one look
// and one light are one mesh, whatever part they are of. Types only.
import type * as api from '@drydock-soh/core/api';
import type { EngineStreaks, LampSprite } from '@drydock-soh/core/api';

/** What a mesh's faces look like (view/ship-scene.ts FaceLook, less what only the editor asks). `own`: a place in `ShipPicture.own`, for a picture that is no slot's. */
export interface PictureLook {
  readonly slot: number;
  readonly opacity: number;
  readonly glow: number;
  /** The surface effect, 0 for none. */
  readonly effect: number;
  readonly own: number | null;
  /** A picture that lies on the face it covers. */
  readonly decal: boolean;
}

/** What lights a mesh. `ambient` null: the light outside, which goes with the place. */
export interface PictureLight {
  readonly ambient: api.Vec3 | null;
  readonly sunsBlocked: boolean;
  readonly glow: api.Vec3;
}

/** One mesh, three corners a triangle. */
export interface PictureMesh {
  readonly look: number;
  readonly light: number;
  /** Of a room the sun doesn't reach: seen from near by alone (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:9159-9183). */
  readonly inner: boolean;
  readonly corners: number;
  /** A ball round it: its middle and radius. */
  readonly ball: readonly [number, number, number, number];
  readonly position: Float32Array;
  /** Four a corner, of 32,767; the fourth is nothing. */
  readonly normal: Int16Array;
  readonly uv: Float32Array;
  /** Four a corner, of 255. */
  readonly paint: Uint8Array;
  /** The same, the fourth nothing. */
  readonly glow: Uint8Array;
  readonly shine: Float32Array;
  /** For a look with an effect alone. */
  readonly effectUv: Float32Array | null;
  readonly effectInt: Float32Array | null;
  /** Of a ship that moves, for a turret or gear, which has meshes of its own. `state`: the gear's stored state these faces are of; null for a turret, whose `faces` are the stored face of each triangle (turretPose). */
  readonly part?: { readonly id: number; readonly state: number | null; readonly faces: Int32Array | null };
}

/** What a ship with a crew shows besides its faces (renderer/preview/enemy-view.ts). */
export interface PictureMoves {
  /** Each gear, with the states that have faces. */
  readonly gear: readonly { readonly part: number; readonly drawn: readonly number[] }[];
  /** The lamps outside, by their switches. */
  readonly lamps: readonly LampSprite[];
  /** Its engines, for their glow and trail; null for a ship without any that shows. */
  readonly trail: Pick<EngineStreaks, 'glow' | 'color' | 'picture' | 'glowPicture'> | null;
}

/** What a palette slot shows. `library`: that texture, or the one in place of an image that can't be read. */
export interface PictureSlot {
  readonly image: Uint8Array | null;
  readonly library: number | null;
}

/** RGBA, top row first. */
export interface PictureOwn {
  readonly w: number;
  readonly h: number;
  readonly px: Uint8Array;
  readonly clampU: boolean;
  readonly clampV: boolean;
  readonly mipmaps: boolean;
}

export interface ShipPicture {
  readonly looks: readonly PictureLook[];
  readonly lights: readonly PictureLight[];
  /** The largest first. */
  readonly meshes: readonly PictureMesh[];
  readonly slots: readonly PictureSlot[];
  readonly own: readonly PictureOwn[];
  /** From corner to corner of the box round it, ft. */
  readonly across: number;
  /** Null or left out for a target that stands still. */
  readonly moves?: PictureMoves | null;
}
