// SPDX-License-Identifier: MIT
// The wheel's zoom (renderer/view/zoom.ts): toward the surface under the pointer with zoom to mouse on, else toward
// the point at the orbit target's depth, as before.
import * as THREE from 'three';
import { describe, expect, it } from 'vitest';
import { applyOrbit, eyeOf, zoomAt, type Orbit } from '../src/renderer/view/camera-math';
import { wheelZoom, zoomToward } from '../src/renderer/view/zoom';

const ASPECT = 1.5;
const base: Orbit = { target: [10, 20, 5], distance: 100, yaw: 0.7, pitch: 0.3, ortho: false };

function camOf(o: Orbit): THREE.PerspectiveCamera | THREE.OrthographicCamera {
  const cam = o.ortho ? new THREE.OrthographicCamera() : new THREE.PerspectiveCamera();
  applyOrbit(cam, o, ASPECT);
  return cam;
}
const onScreen = (o: Orbit, p: readonly number[]): [number, number] => {
  const v = new THREE.Vector3(p[0], p[1], p[2]).project(camOf(o));
  return [v.x, v.y];
};
const unit = (v: readonly number[]): number[] => {
  const l = Math.hypot(...v);
  return v.map((x) => x / l);
};
const sub = (a: readonly number[], b: readonly number[]): number[] => a.map((x, i) => x - b[i]!);
/** A point between the eye and the target, off the view's center. */
const near: [number, number, number] = (() => {
  const e = eyeOf(base);
  return [0.6 * e[0] + 0.4 * base.target[0] + 3, 0.6 * e[1] + 0.4 * base.target[1] - 2, 0.6 * e[2] + 0.4 * base.target[2] + 1];
})();

describe('zoom to the mouse position', () => {
  it('zoomToward keeps the pointed point on the same ray from the camera and moves closer by the factor', () => {
    const o = zoomToward(base, near, 0.85);
    const before = sub(near, eyeOf(base));
    const after = sub(near, eyeOf(o));
    const u0 = unit(before);
    const u1 = unit(after);
    u0.forEach((x, i) => expect(u1[i]).toBeCloseTo(x, 9));
    expect(Math.hypot(...after)).toBeCloseTo(0.85 * Math.hypot(...before), 9);
    expect(o.distance).toBeCloseTo(85, 9);
    expect([o.yaw, o.pitch, o.ortho]).toEqual([base.yaw, base.pitch, false]);
    const [x0, y0] = onScreen(base, near);
    const [x1, y1] = onScreen(o, near);
    expect(x1).toBeCloseTo(x0, 9);
    expect(y1).toBeCloseTo(y0, 9);
    // Out again: the same ray, farther by the factor.
    const out = zoomToward(base, near, 1 / 0.85);
    expect(Math.hypot(...sub(near, eyeOf(out)))).toBeCloseTo(Math.hypot(...before) / 0.85, 9);
  });

  it('in an orthographic view the point stays put on screen while the scale changes', () => {
    const ortho = { ...base, ortho: true };
    const o = zoomToward(ortho, near, 0.85);
    expect(o.ortho).toBe(true);
    expect(o.distance).toBeCloseTo(85, 9);
    const [x0, y0] = onScreen(ortho, near);
    const [x1, y1] = onScreen(o, near);
    expect(x1).toBeCloseTo(x0, 9);
    expect(y1).toBeCloseTo(y0, 9);
    // A point beside it moves away from it on screen: the scale changed.
    const beside = [near[0] + 5, near[1], near[2]];
    const d0 = Math.hypot(...sub(onScreen(ortho, beside), [x0, y0]));
    const d1 = Math.hypot(...sub(onScreen(o, beside), [x1, y1]));
    expect(d1).toBeCloseTo(d0 / 0.85, 9);
  });

  it('over a surface nearer than the target, on and off differ; over empty space they are equal', () => {
    const at = { orbit: base, steps: 1, ndc: [0.3, -0.2] as [number, number], aspect: ASPECT };
    const on = wheelZoom({ ...at, toMouse: true, surface: near });
    const off = wheelZoom({ ...at, toMouse: false, surface: near });
    expect(off).toEqual(zoomAt(base, 1, [0.3, -0.2], ASPECT));
    expect(on).toEqual(zoomToward(base, near, 0.85));
    expect(on).not.toEqual(off);
    // The step is measured to the surface: the eye ends 15% nearer to it, not 15 ft nearer to the target's depth.
    expect(Math.hypot(...sub(near, eyeOf(on)))).toBeCloseTo(0.85 * Math.hypot(...sub(near, eyeOf(base))), 9);
    expect(wheelZoom({ ...at, toMouse: true, surface: null })).toEqual(off);
    expect(wheelZoom({ ...at, steps: -1, toMouse: true, surface: null })).toEqual(zoomAt(base, -1, [0.3, -0.2], ASPECT));
  });
});
