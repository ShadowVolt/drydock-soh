// SPDX-License-Identifier: MIT
// The wheel's zoom, moved out of view-pane.ts. With zoom to mouse position on (Settings.zoomToMouse, Preferences ›
// View) and a surface under the pointer, a notch moves the camera toward that surface point, which stays under the
// pointer, and the step is measured to it: the view closes in on a wall or a floor inside the ship however far behind
// it the orbit target lies. Off, or over empty space, a notch zooms toward the point at the target's depth under the
// pointer, as it always has (camera-math.ts zoomAt).
//
// Prior art: Blender's Preferences › Navigation › Zoom to Mouse Position, which zooms toward the point under the cursor
// instead of the view's center; CAD viewers that zoom toward the picked surface depth.
import type * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import { ctrlHeld, type Binding } from '../../shared/keys';
import { wheelAction } from '../mouse-map';
import { MAX_DISTANCE, MIN_DISTANCE, ZOOM_STEP, zoomAt, type Orbit } from './camera-math';
import type { Viewport } from './viewport';

/**
 * The camera after one wheel step of `factor` toward `point` (which stays under the pointer); the orbit target moves
 * with it. Eye and target are both scaled about `point` by the factor, so the view's direction, and the ray through the
 * point, stay as they were; in an orthographic view the point stays put on screen while the scale changes. The
 * distance keeps zoomAt's bounds; a factor that would pass them is cut short.
 */
export function zoomToward(cam: Orbit, point: api.Vec3, factor: number): Orbit {
  if (![...point, factor, cam.distance, ...cam.target].every(Number.isFinite) || !(factor > 0) || !(cam.distance > 0)) return cam;
  const distance = Math.min(MAX_DISTANCE, Math.max(MIN_DISTANCE, cam.distance * factor));
  const f = distance / cam.distance;
  const target: api.Vec3 = [
    point[0] + (cam.target[0] - point[0]) * f,
    point[1] + (cam.target[1] - point[1]) * f,
    point[2] + (cam.target[2] - point[2]) * f,
  ];
  return { ...cam, target, distance };
}

/** One wheel turn: `steps` notches (positive closer) at `ndc`, with the surface point under the pointer (null for none). */
export interface WheelStep {
  orbit: Orbit;
  steps: number;
  ndc: readonly [number, number];
  aspect: number;
  /** Zoom to mouse position (Settings.zoomToMouse). */
  toMouse: boolean;
  /** Where the pointer's ray meets the first drawn surface the cut leaves (view/landing.ts surfaceAt); null for none. */
  surface: api.Vec3 | null;
}

/** The camera after a wheel turn: toward the surface with zoom to mouse on and one under the pointer, else zoomAt's step. */
export function wheelZoom(w: WheelStep): Orbit {
  if (w.toMouse && w.surface) return zoomToward(w.orbit, w.surface, ZOOM_STEP ** w.steps);
  return zoomAt(w.orbit, w.steps, w.ndc, w.aspect);
}

/**
 * The camera after wheel event `e` at `px` over the view (the zoom row it answers, mouse-map.ts wheelAction), or null
 * when it answers none or the view has no size. `surface` gives where a ray from the pointer meets the drawn surface
 * the cut leaves (view/landing.ts surfaceAt), asked only with zoom to mouse position on.
 */
export function wheelOrbit(
  e: { deltaY: number; shiftKey: boolean; ctrlKey: boolean; metaKey: boolean; altKey: boolean },
  px: readonly [number, number],
  v: { viewport: Pick<Viewport, 'orbit' | 'cssSize' | 'ray'>; keymap: readonly Binding[]; toMouse: boolean; surface: (ray: THREE.Ray) => api.Vec3 | null },
): Orbit | null {
  const a = wheelAction({ deltaY: e.deltaY, shift: e.shiftKey, ctrl: ctrlHeld(e), alt: e.altKey }, v.keymap);
  const [w, h] = v.viewport.cssSize;
  if (!a || w <= 0 || h <= 0) return null;
  const ndc: [number, number] = [(px[0] / w) * 2 - 1, 1 - (px[1] / h) * 2];
  const surface = v.toMouse ? v.surface(v.viewport.ray(px)) : null;
  return wheelZoom({ orbit: v.viewport.orbit, steps: a === 'nav.zoomIn' ? 1 : -1, ndc, aspect: w / h, toMouse: v.toMouse, surface });
}
