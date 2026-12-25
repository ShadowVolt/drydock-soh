// SPDX-License-Identifier: MIT
import * as THREE from 'three';
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { Selection } from '../src/renderer/view/picking';
import { readPng } from './helpers/png';
import { FOV_DEG, PITCH_LIMIT, applyOrbit, eyeOf, flipView, frame, namedView, orbitBy, panBy, viewOf, walkersEye, windowCamera, withUp, zoomAt, type Orbit } from '../src/renderer/view/camera-math';

const ASPECT = 1.5;
const HEIGHT_PX = 600;
const base: Orbit = { target: [10, 20, 5], distance: 100, yaw: 0.7, pitch: 0.3, ortho: false };

function camOf(o: Orbit, aspect = ASPECT): THREE.PerspectiveCamera {
  const cam = new THREE.PerspectiveCamera(FOV_DEG, aspect, 0.1, 1e6);
  applyOrbit(cam, o, aspect);
  cam.updateMatrixWorld(true);
  cam.updateProjectionMatrix();
  return cam;
}
function ndc(o: Orbit, p: readonly [number, number, number], aspect = ASPECT): [number, number] {
  const v = new THREE.Vector3(...p).project(camOf(o, aspect));
  return [v.x, v.y];
}
const sub = (a: readonly number[], b: readonly number[]): number[] => a.map((x, i) => x - b[i]!);
const unit = (v: number[]) => { const l = Math.hypot(...v); return v.map((x) => x / l); };
function close(a: readonly number[], b: readonly number[], eps = 1e-9): void {
  expect(a.length).toBe(b.length);
  a.forEach((x, i) => expect(Math.abs(x - b[i]!)).toBeLessThan(eps));
}
/** The world point at the target's depth that appears at ndc (nx, ny). */
function atTargetDepth(o: Orbit, nx: number, ny: number): [number, number, number] {
  const cam = camOf(o);
  const h = o.distance * Math.tan((FOV_DEG * Math.PI) / 360);
  const m = cam.matrixWorld.elements;
  const right = [m[0]!, m[1]!, m[2]!], up = [m[4]!, m[5]!, m[6]!];
  return [0, 1, 2].map((i) => o.target[i]! + right[i]! * nx * ASPECT * h + up[i]! * ny * h) as [number, number, number];
}
function screenUp(o: Orbit): number[] {
  const m = camOf(o).matrixWorld.elements;
  return [m[4]!, m[5]!, m[6]!];
}
const dir = (eye: readonly number[], target: readonly number[]) => unit(sub(eye, target));

describe('camera math', () => {
  it('orbit keeps the target and distance; pitch stops short of the pole', () => {
    const o = orbitBy(base, 40, -25);
    expect(o.target).toEqual(base.target);
    expect(o.distance).toBe(base.distance);
    // dragging right turns the scene right (the eye goes left, +x from the front); dragging down lifts the eye
    expect(o.yaw).toBeCloseTo(base.yaw + 40 * 0.005, 12);
    expect(o.pitch).toBeCloseTo(base.pitch - 25 * 0.005, 12);
    const eye = eyeOf(o);
    expect(Math.hypot(...sub(eye, o.target))).toBeCloseTo(100, 9);
    expect(orbitBy(base, 0, 1e6).pitch).toBe(PITCH_LIMIT);
    expect(orbitBy(base, 0, -1e6).pitch).toBe(-PITCH_LIMIT);
  });

  it('pan keeps the point under the cursor under it', () => {
    const p = atTargetDepth(base, 0.4, -0.2);
    const [x0, y0] = ndc(base, p);
    const [dx, dy] = [37, -22];
    const o = panBy(base, dx, dy, HEIGHT_PX);
    const [x1, y1] = ndc(o, p);
    // dragging by (dx, dy) pixels carries the point by the same pixels: ndc x moves 2dx/width, y moves -2dy/height
    expect(x1).toBeCloseTo(x0 + (2 * dx) / (HEIGHT_PX * ASPECT), 9);
    expect(y1).toBeCloseTo(y0 - (2 * dy) / HEIGHT_PX, 9);
    expect(o.distance).toBe(base.distance);
    expect(o.yaw).toBe(base.yaw);
  });

  it('zoom moves toward the cursor', () => {
    const p = atTargetDepth(base, 0.5, -0.3);
    const [x0, y0] = ndc(base, p);
    const o = zoomAt(base, 2, [0.5, -0.3], ASPECT);
    expect(o.distance).toBeCloseTo(100 * 0.85 ** 2, 9);
    const [x1, y1] = ndc(o, p);
    expect(x1).toBeCloseTo(x0, 9);
    expect(y1).toBeCloseTo(y0, 9);
    const out = zoomAt(base, -1, [0.5, -0.3], ASPECT);
    expect(out.distance).toBeCloseTo(100 / 0.85, 9);
    const [x2, y2] = ndc(out, p);
    expect(x2).toBeCloseTo(x0, 9);
    expect(y2).toBeCloseTo(y0, 9);
  });

  it('front looks at the bow and top has the bow up', () => {
    // dir(eye, target) is eye minus target: where the eye is, as core's `from` (render/cameras.ts, VIEWS.front.from
    // [0,1,0]; the opposite of Blender's front)
    const o = { ...base, target: [3, 4, 5] as [number, number, number] };
    close(dir(eyeOf(namedView(o, 'front')), o.target), [0, 1, 0]);
    close(dir(eyeOf(namedView(o, 'back')), o.target), [0, -1, 0]);
    close(dir(eyeOf(namedView(o, 'right')), o.target), [1, 0, 0]);
    close(dir(eyeOf(namedView(o, 'left')), o.target), [-1, 0, 0]);
    close(dir(eyeOf(namedView(o, 'top')), o.target), [0, 0, 1], 2e-3);
    close(dir(eyeOf(namedView(o, 'bottom')), o.target), [0, 0, -1], 2e-3);
    expect(screenUp(namedView(o, 'top'))[1]).toBeGreaterThan(0.99);
    expect(screenUp(namedView(o, 'bottom'))[1]).toBeGreaterThan(0.99);
    expect(screenUp(namedView(o, 'front'))[2]).toBeGreaterThan(0.99);
    expect(namedView(o, 'left').distance).toBe(o.distance);
    expect(namedView(o, 'left').target).toEqual(o.target);
  });

  it('framing an empty design does not throw', () => {
    const f = frame({ ...base, target: [9, 9, 9] }, null, 1.5);
    expect(f.distance).toBe(60);
    expect(f.target).toEqual([0, 0, 0]);
  });

  it('a ship far from the origin is framed whole', () => {
    const box = { min: [1950, -80, -10] as [number, number, number], max: [2050, 120, 30] as [number, number, number] };
    for (const aspect of [0.5, 1.5, 3]) {
      for (const ortho of [false, true]) {
        const o = frame({ ...base, ortho }, box, aspect);
        const cam = ortho ? new THREE.OrthographicCamera(-1, 1, 1, -1, 0.1, 1e7) : new THREE.PerspectiveCamera(FOV_DEG, aspect, 0.1, 1e7);
        applyOrbit(cam, o, aspect);
        cam.updateMatrixWorld(true);
        for (const x of [box.min[0], box.max[0]]) for (const y of [box.min[1], box.max[1]]) for (const z of [box.min[2], box.max[2]]) {
          const v = new THREE.Vector3(x, y, z).project(cam);
          expect(Math.abs(v.x), `${aspect} ${ortho}`).toBeLessThanOrEqual(1);
          expect(Math.abs(v.y), `${aspect} ${ortho}`).toBeLessThanOrEqual(1);
          expect(v.z).toBeLessThan(1);
        }
      }
    }
  });

  it('ortho half-height is distance times tan(FOV/2)', () => {
    const cam = new THREE.OrthographicCamera(-1, 1, 1, -1, 0.1, 1e6);
    applyOrbit(cam, { ...base, ortho: true }, 2);
    expect(cam.top).toBeCloseTo(100 * Math.tan((FOV_DEG * Math.PI) / 360), 9);
    expect(cam.right).toBeCloseTo(2 * cam.top, 9);
  });

  describe('degenerate input leaves the orbit alone', () => {
    const box = { min: [-10, -50, -5], max: [10, 50, 5] } as const;
    const finite = (o: Orbit): boolean => [...o.target, o.distance, o.yaw, o.pitch].every(Number.isFinite);

    it('frame with a NaN or zero aspect keeps a finite orbit, and later moves stay finite', () => {
      for (const a of [NaN, 0, Infinity, -1]) {
        const f = frame(base, box as never, a);
        expect(f, `aspect ${a}`).toEqual(base);
        expect(finite(zoomAt(f, 1, [0.2, 0.1], ASPECT))).toBe(true);
        expect(finite(panBy(f, 5, 5, HEIGHT_PX))).toBe(true);
      }
    });

    it('panBy with a zero height or non-finite deltas returns the orbit unchanged', () => {
      expect(panBy(base, 4, 0, 0)).toEqual(base);
      expect(panBy(base, 4, 3, NaN)).toEqual(base);
      expect(panBy(base, NaN, 3, HEIGHT_PX)).toEqual(base);
      expect(panBy(base, 4, Infinity, HEIGHT_PX)).toEqual(base);
    });

    it('zoomAt with NaN steps, a bad ndc or a bad aspect returns the orbit unchanged', () => {
      expect(zoomAt(base, NaN, [0, 0], ASPECT)).toEqual(base);
      expect(zoomAt(base, 1, [NaN, 0], ASPECT)).toEqual(base);
      expect(zoomAt(base, 1, [0, Infinity], ASPECT)).toEqual(base);
      expect(zoomAt(base, 1, [0, 0], NaN)).toEqual(base);
      expect(zoomAt(base, 1, [0, 0], 0)).toEqual(base);
    });

    it('orbitBy with non-finite deltas returns the orbit unchanged', () => {
      expect(orbitBy(base, NaN, 1)).toEqual(base);
      expect(orbitBy(base, 1, Infinity)).toEqual(base);
    });

    it('applyOrbit does not write NaN into the camera', () => {
      const cam = camOf(base);
      const before = cam.position.toArray();
      const aspect = cam.aspect;
      applyOrbit(cam, base, NaN);
      applyOrbit(cam, base, 0);
      applyOrbit(cam, { ...base, distance: NaN }, ASPECT);
      expect(cam.position.toArray()).toEqual(before);
      expect(cam.aspect).toBe(aspect);
      expect(cam.projectionMatrix.elements.every(Number.isFinite)).toBe(true);
    });
  });
});

describe('flipView', () => {
  const o: Orbit = { target: [1, 2, 3], distance: 40, yaw: 0.6, pitch: 0.35, ortho: false };
  const eyeDir = (v: Orbit) => eyeOf(v).map((c, i) => (c - v.target[i]!) / v.distance);
  const same = (a: number[], b: number[]) => a.forEach((c, i) => expect(c).toBeCloseTo(b[i]!, 6));
  it('shows the other side of the named views', () => {
    same(eyeDir(flipView(namedView(o, 'front'))), eyeDir(namedView(o, 'back')));
    same(eyeDir(flipView(namedView(o, 'back'))), eyeDir(namedView(o, 'front')));
    same(eyeDir(flipView(namedView(o, 'right'))), eyeDir(namedView(o, 'left')));
    same(eyeDir(flipView(namedView(o, 'top'))), eyeDir(namedView(o, 'bottom')));
    same(eyeDir(flipView(namedView(o, 'bottom'))), eyeDir(namedView(o, 'top')));
  });
  it('turns a free orbit half a turn about the vertical axis and keeps the rest', () => {
    const f = flipView(o);
    same(eyeDir(f), [-eyeDir(o)[0]!, -eyeDir(o)[1]!, eyeDir(o)[2]!]);
    expect([f.target, f.distance, f.ortho]).toEqual([o.target, o.distance, o.ortho]);
  });
});

describe('the camera Claude gets', () => {
  const tiny = api.applyEdits(api.newDesign('spacecraft', 'Tiny'), [api.addPartOfType('Hull', { faces: api.box([-0.1, -0.1, 9.9], [0.1, 0.1, 10.1]) })]).design;
  const tinyId = tiny.parts[0]!.id;
  /** The mean pixel of the highlight's orange. */
  const meanOrange = (png: Uint8Array): [number, number] => {
    const img = readPng(png);
    let sx = 0, sy = 0, n = 0;
    for (let y = 0; y < img.height; y++) {
      for (let x = 0; x < img.width; x++) {
        const [r, g, b] = img.at(x, y);
        if (r > 120 && r - b > 90 && g > 0.3 * r && g < 0.8 * r) { sx += x; sy += y; n++; }
      }
    }
    expect(n).toBeGreaterThan(0);
    return [sx / n, sy / n];
  };

  it('the camera Claude gets is the one on screen', () => {
    const c = windowCamera({ target: [0, 0, 0], distance: 100, yaw: 0, pitch: 0, ortho: false });
    expect(c.fovDeg).toBe(50); expect(c.orthoHeight).toBeNull(); expect(Math.hypot(...c.eye)).toBeCloseTo(100, 9);
    expect(c.up).toEqual([0, 0, 1]);
    expect(windowCamera({ target: [0, 0, 0], distance: 100, yaw: 0, pitch: 0, ortho: true }).orthoHeight).toBeCloseTo(200 * Math.tan((25 * Math.PI) / 180), 9);
    // at the pole the up vector turns with the view, as the on-screen camera's does
    const top = windowCamera(namedView({ target: [0, 0, 0], distance: 100, yaw: 0, pitch: 0, ortho: false }, 'top'));
    expect(Math.abs(top.up[2])).toBeLessThan(0.01); expect(top.up[1]).toBeGreaterThan(0.99);
    // viewOf carries the selection beside it
    const sel = new Selection(); sel.click(4); sel.shiftClick(2);
    const v = viewOf(sel, { target: [0, 0, 0], distance: 100, yaw: 0, pitch: 0, ortho: false });
    expect(v.selection).toEqual({ parts: [4, 2], active: 2, elements: null }); expect(v.camera.fovDeg).toBe(50);
    // in edit mode, the elements picked on the part go with it
    const elements = { part: 2, mode: 'faces' as const, selector: { faces: [0, 3] }, count: 2 };
    expect(viewOf(sel, { target: [0, 0, 0], distance: 100, yaw: 0, pitch: 0, ortho: false }, elements).selection.elements).toEqual(elements);
  });

  it('a core render from that camera puts the target at the centre', () => {
    for (const ortho of [false, true]) {
      const o: Orbit = { target: [0, 0, 10], distance: 100, yaw: 30, pitch: 20, ortho };
      const { orthoHeight, ...cam } = windowCamera(o);
      const png = api.render(tiny, { view: orthoHeight === null ? cam : { ...cam, orthoHeight }, size: 256, labels: false, highlight: [tinyId] });
      const [x, y] = meanOrange(png);
      expect(Math.abs(x - 128)).toBeLessThan(2); expect(Math.abs(y - 128)).toBeLessThan(2);
    }
  });
});

describe('where one begins who starts Preview from a view', () => {
  const box = { min: [-20, -60, -10], max: [20, 60, 10] } as const;
  const r = Math.hypot(20, 60, 10);
  const at = (o: Orbit): api.Vec3 => walkersEye(o, box as never, 1.6, 60);
  const o: Orbit = { target: [3, 5, 2], distance: 200, yaw: 0.7, pitch: 0.4, ortho: false };
  /** How far off the middle of the view the ship's ball reaches, in degrees. */
  const reach = (o: Orbit, eye: api.Vec3): number => {
    const d = Math.hypot(...eye);
    const back = eyeOf({ ...o, distance: 1 }).map((v, k) => v - o.target[k]!);
    return ((Math.acos((eye[0] * back[0]! + eye[1] * back[1]! + eye[2] * back[2]!) / d) + Math.asin(r / d)) * 180) / Math.PI;
  };

  it('is at the camera, near or far', () => {
    for (const distance of [0.5, 40, 200, 400]) expect(at({ ...o, distance })).toEqual(eyeOf({ ...o, distance }).map((v) => expect.closeTo(v, 9)));
    expect(walkersEye(o, null, 1.6, 60)).toEqual(eyeOf(o));
  });

  it('of an orthographic view, or one very far off, is where all of the ship is just in view, on the same line', () => {
    for (const v of [{ ...o, ortho: true }, { ...o, ortho: true, distance: 1, target: [40, 90, 0] }, { ...o, distance: 50_000 }] as Orbit[]) {
      const eye = at(v);
      const back = eyeOf({ ...v, distance: 1 }).map((x, k) => x - v.target[k]!);
      const off = eye.map((x, k) => x - v.target[k]!);
      const along = Math.hypot(...off);
      expect(off).toEqual(back.map((x) => expect.closeTo(x * along, 6)));
      expect(reach(v, eye)).toBeLessThan(30);
      expect(reach(v, eye)).toBeGreaterThan(24);
    }
  });
});

describe('a view that is leveled to a tilted room', () => {
  it("keeps the eye where it is, has the room's up on the screen, and comes back", () => {
    const up: api.Vec3 = [Math.sin(0.6), 0, Math.cos(0.6)];
    const o: Orbit = { target: [1, 2, 3], distance: 40, yaw: 0.7, pitch: 0.3, ortho: false };
    const level = withUp(o, up);
    eyeOf(level).forEach((x, i) => expect(x).toBeCloseTo(eyeOf(o)[i]!, 6));
    // Turned a quarter about the room's up, the eye is as high over its floor as before.
    const high = (q: Orbit): number => eyeOf(q).reduce((n, x, i) => n + (x - q.target[i]!) * up[i]!, 0);
    expect(high({ ...level, yaw: level.yaw + Math.PI / 2 })).toBeCloseTo(high(level), 6);
    const back = withUp(level);
    expect([back.up, back.yaw, back.pitch].map((x) => (typeof x === 'number' ? Math.round(x * 1e6) / 1e6 : x))).toEqual([undefined, 0.7, 0.3]);
  });
});
