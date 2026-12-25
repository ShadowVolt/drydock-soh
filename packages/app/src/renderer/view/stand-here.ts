// SPDX-License-Identifier: MIT
// Stand here: the camera at the game character's eye height over a floor point, looking level the way the view faced,
// in perspective, with the orbit target 3 ft ahead so a turn turns about a spot just in front of the eye. Pure math
// over the viewport's Orbit; the page's camera moves (view/camera-moves.ts) pick the floor and apply the pose. The field
// of view stays the viewport's own.
//
// Where down is another than the ship's, in a cylinder or a ball, the feet are on the floor there and up is up there (room-down.ts).
//
// Prior art: first-person editor cameras (Unreal's, Blender's Walk Navigation starting from the view) put the eye at a
// set height over the ground and keep the heading the view had, dropping its pitch.
import type * as api from '@drydock-soh/core/api';
import { intoUp, outOfUp, type Orbit } from './camera-math';

/** How far ahead of the eye the orbit target sits, in feet. */
export const STAND_TARGET_FT = 3;

/** A surface counts as a floor when this much of its normal is up there (about 45° or flatter). */
const FLOOR_UP = 0.7;

/**
 * The camera standing at `floor`, eyes `eyeFt` up, looking level along `facing` (its level part; +y when it has none),
 * the orbit target 3 ft ahead, in perspective. `up`: what is up there; left out, the ship's.
 */
export function standPose(floor: api.Vec3, facing: api.Vec3, eyeFt: number, up?: api.Vec3): Orbit {
  let [x, y] = intoUp(up, facing);
  const l = Math.hypot(x, y);
  if (!(l > 1e-9)) [x, y] = [0, 1];
  else [x, y] = [x / l, y / l];
  const [ahead, over] = [outOfUp(up, [x, y, 0]), up ?? ([0, 0, 1] as const)];
  const at = (k: 0 | 1 | 2): number => floor[k] + over[k] * eyeFt + ahead[k] * STAND_TARGET_FT;
  // The orbit's eye is target + distance·(sin yaw, cos yaw) at pitch 0, so the look (target − eye) is −(sin, cos).
  return { target: [at(0), at(1), at(2)], distance: STAND_TARGET_FT, yaw: Math.atan2(-x, -y), pitch: 0, ortho: false, ...(up ? { up } : {}) };
}

/**
 * Whether the surface under the pointer (its point and world normal, null for none) is a floor to stand on: one facing
 * `up`, the ship's when left out. Otherwise why not, for the status bar.
 */
export function floorAt(hit: { point: api.Vec3; normal: api.Vec3 } | null, up: api.Vec3 = [0, 0, 1]): { floor: api.Vec3 } | { floor: null; why: 'notFloor' | 'nothing' } {
  if (!hit) return { floor: null, why: 'nothing' };
  const { normal: n } = hit;
  return n[0] * up[0] + n[1] * up[1] + n[2] * up[2] > FLOOR_UP ? { floor: hit.point } : { floor: null, why: 'notFloor' };
}
