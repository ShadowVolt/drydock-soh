// SPDX-License-Identifier: MIT
// The View's camera as Blender has it: an orbit around a target point, pan and zoom that keep the point under the
// cursor where it is. Pure math over a plain Orbit record; applyOrbit writes it into a three.js camera. Feet, radians,
// z up, y toward the bow as the designer lays a ship out. No DOM.
import type * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import type { WindowView } from '@drydock-soh/tools';
import type { Box } from './ship-scene';
import type { Selection } from './picking';

/** `up`: what is up on the screen, of length 1, and yaw and pitch are told about it; left out, the ship's own up. Only somebody who stands where down is another has one. */
export interface Orbit { target: api.Vec3; distance: number; yaw: number; pitch: number; ortho: boolean; up?: api.Vec3 }

const Z: api.Vec3 = [0, 0, 1];
/** The three axes of a frame whose z is `up`: the ship's, turned the shortest way. */
function axesOf([a, b, c]: api.Vec3): readonly [api.Vec3, api.Vec3, api.Vec3] {
  if (c < -1 + 1e-9) return [[1, 0, 0], [0, -1, 0], [0, 0, -1]];
  const k = 1 / (1 + c);
  return [[1 - k * a * a, -k * a * b, -a], [-k * a * b, 1 - k * b * b, -b], [a, b, c]];
}
/** A direction told about `up`, in the ship; and one of the ship's, told about `up`. */
export function outOfUp(up: api.Vec3 | undefined, v: api.Vec3): api.Vec3 {
  if (!up) return v;
  const [x, y, z] = axesOf(up);
  return [x[0] * v[0] + y[0] * v[1] + z[0] * v[2], x[1] * v[0] + y[1] * v[1] + z[1] * v[2], x[2] * v[0] + y[2] * v[1] + z[2] * v[2]];
}
export function intoUp(up: api.Vec3 | undefined, v: api.Vec3): api.Vec3 {
  if (!up) return v;
  return axesOf(up).map((a) => a[0] * v[0] + a[1] * v[1] + a[2] * v[2]) as unknown as api.Vec3;
}
/** The way from the target to the eye, of length 1. */
const eyeWay = (o: Orbit): api.Vec3 => {
  const cp = Math.cos(o.pitch);
  return outOfUp(o.up, [Math.sin(o.yaw) * cp, Math.cos(o.yaw) * cp, Math.sin(o.pitch)]);
};
/** The same eye looking the same way, with `up` up on the screen; left out, the ship's. */
export function withUp(o: Orbit, up?: api.Vec3): Orbit {
  if (o.up === up) return o;
  const [x, y, z] = intoUp(up, eyeWay(o));
  const { up: _was, ...rest } = o;
  const level = Math.hypot(x, y);
  return { ...rest, yaw: level > 1e-9 ? Math.atan2(x, y) : o.yaw, pitch: clamp(Math.atan2(z, level), -PITCH_LIMIT, PITCH_LIMIT), ...(up ? { up } : {}) };
}

/** Vertical field of view, degrees. An orthographic camera's half-height is distance·tan(FOV/2), so both match. */
export const FOV_DEG = 50;
export const PITCH_LIMIT = Math.PI / 2 - 1e-3;
const RAD_PER_PX = 0.005;
/** One wheel notch's distance factor, toward the view (zoomAt) or the surface under the pointer (zoom.ts). */
export const ZOOM_STEP = 0.85;
export const MIN_DISTANCE = 0.1;
export const MAX_DISTANCE = 1e6;
const FRAME_MARGIN = 1.15;
const EMPTY_DISTANCE = 60;
const TAN_HALF = Math.tan((FOV_DEG * Math.PI) / 360);

/** The camera's right and up vectors in the world. Yaw 0, pitch 0 looks at the bow from +y, as core's front. */
function basis(o: Orbit): { right: api.Vec3; up: api.Vec3 } {
  const cy = Math.cos(o.yaw), sy = Math.sin(o.yaw), cp = Math.cos(o.pitch), sp = Math.sin(o.pitch);
  // eye direction e = (sy·cp, cy·cp, sp); right = (-e) × z normalised = (-cy, sy, 0); up = right × (-e)
  const right: api.Vec3 = [-cy, sy, 0];
  const up: api.Vec3 = [-sy * sp, -cy * sp, cp];
  return { right: outOfUp(o.up, right), up: outOfUp(o.up, up) };
}

export function eyeOf(o: Orbit): api.Vec3 {
  if (o.up) {
    const e = eyeWay(o);
    return [o.target[0] + o.distance * e[0], o.target[1] + o.distance * e[1], o.target[2] + o.distance * e[2]];
  }
  const cp = Math.cos(o.pitch);
  return [
    o.target[0] + o.distance * Math.sin(o.yaw) * cp,
    o.target[1] + o.distance * Math.cos(o.yaw) * cp,
    o.target[2] + o.distance * Math.sin(o.pitch),
  ];
}

export function applyOrbit(cam: THREE.PerspectiveCamera | THREE.OrthographicCamera, o: Orbit, aspect: number): void {
  // a view that has not been laid out (0×0 canvas, aspect NaN or 0) leaves the camera as it was
  if (!sizeOk(aspect) || !orbitOk(o)) return;
  const eye = eyeOf(o);
  cam.up.set(...(o.up ?? Z));
  cam.position.set(eye[0], eye[1], eye[2]);
  cam.lookAt(o.target[0], o.target[1], o.target[2]);
  cam.near = Math.max(0.01, o.distance * 0.01);
  cam.far = o.distance * 1000 + 1000;
  if ('isOrthographicCamera' in cam && cam.isOrthographicCamera) {
    const h = o.distance * TAN_HALF;
    cam.top = h; cam.bottom = -h; cam.right = h * aspect; cam.left = -h * aspect;
  } else {
    (cam as THREE.PerspectiveCamera).fov = FOV_DEG;
    (cam as THREE.PerspectiveCamera).aspect = aspect;
  }
  cam.updateProjectionMatrix();
  cam.updateMatrixWorld(true);
}

/**
 * The camera's right, up and back (toward the viewer) as world unit vectors: the columns of its world matrix, so the
 * axis gizmo turns with exactly the rotation the view is drawn with.
 */
export function cameraBasis(cam: THREE.Camera): { right: api.Vec3; up: api.Vec3; toward: api.Vec3 } {
  const m = cam.matrixWorld.elements;
  const col = (i: number): api.Vec3 => [m[i * 4]!, m[i * 4 + 1]!, m[i * 4 + 2]!];
  return { right: col(0), up: col(1), toward: col(2) };
}

/** Every input is a finite number; a size that is divided by must also be above zero. */
const ok = (...v: number[]): boolean => v.every(Number.isFinite);
const sizeOk = (v: number): boolean => Number.isFinite(v) && v > 0;
const orbitOk = (o: Orbit): boolean => ok(...o.target, o.distance, o.yaw, o.pitch);

const clamp = (v: number, lo: number, hi: number): number => Math.min(hi, Math.max(lo, v));

/** Dragging right turns the scene to the right (the eye moves left); dragging down lifts the eye. */
export function orbitBy(o: Orbit, dxPx: number, dyPx: number): Orbit {
  if (!ok(dxPx, dyPx) || !orbitOk(o)) return o;
  return { ...o, yaw: o.yaw + dxPx * RAD_PER_PX, pitch: clamp(o.pitch + dyPx * RAD_PER_PX, -PITCH_LIMIT, PITCH_LIMIT) };
}

/** Carries the scene by the pointer: the point at the target's depth under the cursor stays under it. */
export function panBy(o: Orbit, dxPx: number, dyPx: number, heightPx: number): Orbit {
  if (!ok(dxPx, dyPx) || !sizeOk(heightPx) || !orbitOk(o)) return o;
  const s = (2 * o.distance * TAN_HALF) / heightPx; // feet per pixel at the target's depth
  const { right, up } = basis(o);
  const target: api.Vec3 = [
    o.target[0] - right[0] * dxPx * s + up[0] * dyPx * s,
    o.target[1] - right[1] * dxPx * s + up[1] * dyPx * s,
    o.target[2] - right[2] * dxPx * s + up[2] * dyPx * s,
  ];
  return { ...o, target };
}

/** distance·0.85^steps (positive steps move closer). The point at the target's depth under ndc keeps its place. */
export function zoomAt(o: Orbit, steps: number, ndc: readonly [number, number], aspect: number): Orbit {
  if (!ok(steps, ndc[0], ndc[1]) || !sizeOk(aspect) || !orbitOk(o)) return o;
  const distance = clamp(o.distance * ZOOM_STEP ** steps, MIN_DISTANCE, MAX_DISTANCE);
  const k = (o.distance - distance) * TAN_HALF; // half-height lost (gained, when negative) at the target's depth
  const { right, up } = basis(o);
  const ax = ndc[0] * aspect * k, ay = ndc[1] * k;
  const target: api.Vec3 = [
    o.target[0] + right[0] * ax + up[0] * ay,
    o.target[1] + right[1] * ax + up[1] * ay,
    o.target[2] + right[2] * ax + up[2] * ay,
  ];
  return { ...o, distance, target };
}

/**
 * Looks from the named side: the eye sits where core's `from` puts it (packages/core-rs/rust/src/render/cameras.rs:
 * front [0,1,0], back [0,-1,0], left [-1,0,0], right [1,0,0], top [0,0,1], bottom [0,0,-1]). `VIEWS` is not exported
 * from core's api (only VIEW_NAMES is), so the directions are mirrored here as yaw and pitch. Top and bottom keep the
 * bow up the screen, as core's `up: [0,1,0]` does; the pitch stops at PITCH_LIMIT, a hair short of the pole. The ship's up is up again.
 */
export function namedView(was: Orbit, v: 'front' | 'back' | 'right' | 'left' | 'top' | 'bottom'): Orbit {
  const o = withUp(was);
  const h = Math.PI / 2;
  switch (v) {
    case 'front': return { ...o, yaw: 0, pitch: 0 };
    case 'back': return { ...o, yaw: Math.PI, pitch: 0 };
    case 'right': return { ...o, yaw: h, pitch: 0 };
    case 'left': return { ...o, yaw: -h, pitch: 0 };
    case 'top': return { ...o, yaw: Math.PI, pitch: PITCH_LIMIT };
    case 'bottom': return { ...o, yaw: 0, pitch: -PITCH_LIMIT };
  }
}

/**
 * Blender's numpad 9: the view from the opposite side. The orbit turns half a turn about the vertical axis, which
 * swaps front and back and right and left. Looking straight down or up (pitch at the limit) swaps top and bottom
 * too, with the bow still up the screen. A free orbit is turned half a turn about the vertical axis and keeps its
 * pitch, so the eye ends up on the far side at the same height.
 */
export function flipView(was: Orbit): Orbit {
  const o = withUp(was);
  if (!orbitOk(o)) return o;
  let yaw = o.yaw + Math.PI;
  if (yaw > Math.PI) yaw -= 2 * Math.PI;
  const atPole = Math.abs(o.pitch) >= PITCH_LIMIT;
  return { ...o, yaw, pitch: atPole ? -o.pitch : o.pitch };
}

/** The box's bounding sphere fills the view with a 1.15 margin, the ship's up upright; no box looks at the origin from 60 ft. */
export function frame(was: Orbit, box: Box | null, aspect: number): Orbit {
  const o = withUp(was);
  if (!sizeOk(aspect) || !orbitOk(o)) return o;
  if (!box) return { ...o, target: [0, 0, 0], distance: EMPTY_DISTANCE };
  if (!ok(...box.min, ...box.max)) return o;
  const target: api.Vec3 = [(box.min[0] + box.max[0]) / 2, (box.min[1] + box.max[1]) / 2, (box.min[2] + box.max[2]) / 2];
  const r = Math.max(0.5, Math.hypot(box.max[0] - box.min[0], box.max[1] - box.min[1], box.max[2] - box.min[2]) / 2);
  // the narrower half-angle decides: vertical always, horizontal when the window is taller than it is wide
  const half = Math.min(FOV_DEG * Math.PI / 360, Math.atan(TAN_HALF * aspect));
  // an orthographic view's half-extent is distance·tan; a perspective sphere is tangent to the view cone at r/sin
  const distance = clamp((r * FRAME_MARGIN) / (o.ortho ? Math.tan(half) : Math.sin(half)), MIN_DISTANCE, MAX_DISTANCE);
  return { ...o, target, distance };
}

/** A view from so many times farther than shows the whole ship counts as very distant. */
const VERY_DISTANT = 3;

/**
 * The eye of one who begins Preview at this view: the camera's place. An orthographic view has none, and from a very distant one the ship is a speck and minutes away: for those,
 * the nearest place on the line of sight from which all of the ship (`box`) is seen, with Preview's own lens (`fovDeg`, top to bottom).
 */
export function walkersEye(o: Orbit, box: Box | null, aspect: number, fovDeg: number): api.Vec3 {
  if (!box || !sizeOk(aspect) || !orbitOk(o) || !ok(...box.min, ...box.max)) return eyeOf(o);
  const one = eyeOf({ ...o, distance: 1 });
  const back = one.map((v, k) => v - o.target[k]!);
  const middle = [0, 1, 2].map((k) => (box.min[k]! + box.max[k]!) / 2 - o.target[k]!);
  const r = Math.max(0.5, Math.hypot(...box.max.map((v, k) => v - box.min[k]!)) / 2) * FRAME_MARGIN;
  const tan = Math.tan((fovDeg * Math.PI) / 360);
  const half = Math.atan(tan * Math.min(1, aspect));
  // The ball round the ship, its middle `along` the line and `aside` of it, touches the edge of the view from here on.
  const along = middle.reduce((n, v, k) => n + v * back[k]!, 0);
  const aside = Math.hypot(...middle.map((v, k) => v - along * back[k]!));
  const away = (r + aside * Math.cos(half)) / Math.sin(half);
  const distance = o.ortho || o.distance - along > VERY_DISTANT * away ? along + away : o.distance;
  return [o.target[0] + back[0]! * distance, o.target[1] + back[1]! * distance, o.target[2] + back[2]! * distance];
}

/**
 * The camera as Claude's render_view gets it: the eye, the target and the lens of the view on screen. Up is world z
 * or the orbit's own, as applyOrbit sets it; within a hair of a pole, where z is nearly along the view, it is the view's own up, so the
 * render turns with the screen. An orthographic view gives the feet seen bottom to top, 2·distance·tan(FOV/2).
 */
export function windowCamera(o: Orbit): WindowView['camera'] {
  const nearPole = Math.abs(Math.cos(o.pitch)) < 0.01;
  return {
    eye: eyeOf(o),
    target: [o.target[0], o.target[1], o.target[2]],
    up: nearPole ? basis(o).up : (o.up ?? [0, 0, 1]),
    fovDeg: FOV_DEG,
    orthoHeight: o.ortho ? 2 * o.distance * TAN_HALF : null,
  };
}

/**
 * What the page tells the document worker: the selection (ids in order, the active one last), in edit mode the
 * elements picked on the part (null in object mode or with none picked), the camera, the parts local view shows
 * (null while it is off), the display mode (left out when not given), and the planes the view is cut by (the floor
 * view, height cut and clipping box: left out when there are none).
 */
export function viewOf(
  selection: Selection,
  o: Orbit,
  elements: WindowView['selection']['elements'] = null,
  localView: readonly number[] | null = null,
  display?: NonNullable<WindowView['display']>,
  planes: readonly THREE.Plane[] = [],
): WindowView {
  const clip = planes.map(clipOf);
  return { selection: { parts: [...selection.ids], active: selection.active, elements }, camera: windowCamera(o), localView, ...(display ? { display: { ...display } } : {}), ...(clip.length ? { clip } : {}) };
}

/**
 * A three.js clip plane (keeping n·p + c ≥ 0) as core's RenderOptions.clip has it (keeping normal·p ≤ offset): the
 * normal turned round, the constant as the offset.
 */
export function clipOf(p: THREE.Plane): { normal: api.Vec3; offset: number } {
  return { normal: [-p.normal.x || 0, -p.normal.y || 0, -p.normal.z || 0], offset: p.constant };
}
