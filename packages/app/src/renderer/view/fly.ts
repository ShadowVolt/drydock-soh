// SPDX-License-Identifier: MIT
// A camera move that takes a moment, so that one sees where the view went. Any other move of the camera ends it.
//
// Prior art: Blender's Smooth View, which takes 200 ms for a named view and for Frame Selected.
import { withUp, type Orbit } from './camera-math';

/** How long a flight takes, in ms. */
export const FLY_MS = 380;

const mix = (a: number, b: number, t: number): number => a + (b - a) * t;
/** The way round from `a` to `b` in radians, the shorter one. */
const turn = (a: number, b: number): number => {
  const d = (b - a) % (2 * Math.PI);
  return d > Math.PI ? d - 2 * Math.PI : d < -Math.PI ? d + 2 * Math.PI : d;
};

/**
 * Moves `v`'s camera to `to`, slowing toward the end; the answer stops it where it is. Whoever else moves the camera meanwhile
 * has it from then on. `done`: it is there, and wasn't stopped.
 */
export function flyTo(v: { orbit: Orbit; invalidate(): void }, to: Orbit, ms: number = FLY_MS, done?: () => void): () => void {
  const was = v.orbit;
  const put = (o: Orbit): void => {
    v.orbit = o;
    v.invalidate();
  };
  if (!(ms > 0)) {
    put(to);
    done?.();
    return () => undefined;
  }
  const start = performance.now();
  const from = withUp(was, to.up);
  const yaw = turn(from.yaw, to.yaw);
  /** The camera as the flight left it last: another there means that somebody else moved it. */
  let last = was;
  let frame: number | null = null;
  const step = (now: number): void => {
    frame = null;
    if (v.orbit !== last) return;
    const k = Math.min(1, Math.max(0, (now - start) / ms));
    if (k === 1) {
      put(to);
      return done?.();
    }
    const e = 1 - (1 - k) ** 3;
    last = {
      target: [mix(from.target[0], to.target[0], e), mix(from.target[1], to.target[1], e), mix(from.target[2], to.target[2], e)],
      distance: mix(from.distance, to.distance, e),
      yaw: from.yaw + yaw * e,
      pitch: mix(from.pitch, to.pitch, e),
      ortho: to.ortho,
      ...(to.up ? { up: to.up } : {}),
    };
    put(last);
    frame = requestAnimationFrame(step);
  };
  frame = requestAnimationFrame(step);
  return () => {
    if (frame !== null) cancelAnimationFrame(frame);
    frame = null;
  };
}
