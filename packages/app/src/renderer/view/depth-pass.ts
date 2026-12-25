// SPDX-License-Identifier: MIT
// Which points are in sight, for edit mode's box select and click picks: one render of the parts' depth, read back once,
// then a lookup per point. WebGL can't read a depth buffer back, so the depth is packed into an RGBA8 colour target
// (three's MeshDepthMaterial with RGBADepthPacking) and unpacked here. Core's render/pixel-owners.ts answers the same
// question for core's own software render, not for the page's WebGL view, so it can't serve here.
//
// Prior art: Blender's occlusion-aware selection in solid shading, which reads its own depth buffer for the box. A
// raycast per point would cost far too much on a 50 000-triangle part.
//
// A look whose image is fully transparent is left out of the render, as the game draws nothing there (passMaterials,
// shared with id-pass.ts), and so is the glass round one texture alone (ShipScene.setOnly), which hides nothing.
//
// Known limit: a look with a cut-out in an otherwise opaque image (alphaTest) is drawn solid, so the cut-out still
// hides the points behind it, for edit mode's picks and the measure tool's Ctrl snap alike.
import * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import { passMaterials } from './id-pass';
import type { ShipScene } from './ship-scene';

/**
 * The unpacking, DOM-free: RGBA bytes back to a 0-1 depth, as three's unpackRGBAToDepth does
 * (src/renderers/shaders/ShaderChunk/packing.glsl.js: dot(v, UnpackFactors4), with v the bytes over 255).
 */
export function unpackDepth(r: number, g: number, b: number, a: number): number {
  const down = 255 / 256;
  return (r / 255) * (down / 1) + (g / 255) * (down / 256) + (b / 255) * (down / 65536) + (a / 255) / 16777216;
}

/**
 * The depth pass's precision as a window depth (0 to 1). MeshDepthMaterial works the depth out in 32-bit floats from
 * values near 1, where a step is 2^-24 to 2^-23, and the interpolation across a triangle adds a few more: eight steps of
 * 2^-24 cover it. The RGBA packing keeps 2^-32, far finer.
 */
const WINDOW_DEPTH_STEP = 2 ** -21;

/** What depthStep needs of the camera: its kind and its planes, in feet. */
export interface DepthView {
  ortho: boolean;
  near: number;
  far: number;
}

/**
 * The smallest difference in depth along the view, in feet, that the depth pass tells apart at `along` feet: a window
 * depth step over the window depth's change per foot there. Orthographic depth is linear, so the step is the same
 * everywhere; perspective depth bunches up toward the far plane, so the step grows with the square of the distance.
 */
export function depthStep(v: DepthView, along: number): number {
  const perFoot = v.ortho ? 1 / (v.far - v.near) : (v.near * v.far) / (along * along * (v.far - v.near));
  return WINDOW_DEPTH_STEP / perFoot;
}

/**
 * Whether a point `pointFt` along the view (its distance in front of the camera's plane) is in sight where the nearest
 * thing drawn at its pixel is `drawnFt` along the view (Infinity: nothing drawn): no more than `slackFt` behind it.
 * Measured along the view, not in the depth buffer's own units, which bunch up toward the far plane.
 */
export function depthVisible(pointFt: number, drawnFt: number, slackFt: number): boolean {
  if (!Number.isFinite(drawnFt)) return true;
  return pointFt <= drawnFt + slackFt;
}

/**
 * A fast projector for `camera` as placed now: a world point to CSS pixels from the canvas's top left, and its depth
 * along the view in feet (negative or zero: behind the camera). One matrix for every point, no allocation per call.
 */
export function projector(camera: THREE.Camera, size: readonly [number, number]): (p: api.Vec3) => [number, number, number] {
  const m = new THREE.Matrix4().multiplyMatrices(camera.projectionMatrix, camera.matrixWorldInverse).elements;
  const v = camera.matrixWorldInverse.clone().elements;
  const [w, h] = size;
  return (p) => {
    const [x, y, z] = p;
    const cw = m[3]! * x + m[7]! * y + m[11]! * z + m[15]!;
    const cx = (m[0]! * x + m[4]! * y + m[8]! * z + m[12]!) / cw;
    const cy = (m[1]! * x + m[5]! * y + m[9]! * z + m[13]!) / cw;
    const along = -(v[2]! * x + v[6]! * y + v[10]! * z + v[14]!);
    return [((cx + 1) / 2) * w, ((1 - cy) / 2) * h, along];
  };
}

/** A depth along the view, in feet, from a 0-1 window depth, for `camera`'s near and far planes. */
function alongView(camera: THREE.Camera, depth: number): number {
  const c = camera as THREE.PerspectiveCamera | THREE.OrthographicCamera;
  const { near, far } = c;
  if ('isOrthographicCamera' in c && c.isOrthographicCamera) return near + depth * (far - near);
  return (near * far) / (far - depth * (far - near));
}

/**
 * The depth pass's material: depth packed into RGBA8 (RGBADepthPacking), front faces only as the game draws them, and
 * clipped by `clip` (ShipScene.clipPlanes) as the drawn parts are, so what a cut view hides hides nothing here. DOM-free.
 */
export function depthMaterial(clip: readonly THREE.Plane[]): THREE.MeshDepthMaterial {
  const m = new THREE.MeshDepthMaterial({ depthPacking: THREE.RGBADepthPacking, side: THREE.FrontSide });
  if (clip.length > 0) m.clippingPlanes = [...clip];
  return m;
}

/** pointsInSight for `points` on one render of the scene's parts (depthPicture has the arguments). */
export function visibleTest(
  renderer: THREE.WebGLRenderer,
  scene: ShipScene,
  camera: THREE.Camera,
  size: readonly [number, number],
  points: readonly api.Vec3[],
  parts?: readonly number[],
  o?: { clip?: readonly THREE.Plane[] },
): (point: number) => boolean {
  return depthPicture(renderer, scene, camera, size, { ...(parts ? { parts } : {}), ...o }).sight(points);
}

/** What one render of the parts' depth tells, as long as neither the camera nor the parts change. */
export interface DepthPicture {
  /** The test for `points` by index (pointsInSight). */
  sight(points: readonly api.Vec3[]): (point: number) => boolean;
}

/** Drawing groups `groups` with the triangles of `faces` in groups of material `off`: they are left out of a render that way. */
export function groupsWithout(
  groups: readonly { start: number; count: number; materialIndex?: number }[],
  drawnToFace: ArrayLike<number>,
  faces: ReadonlySet<number>,
  off: number,
): { start: number; count: number; materialIndex: number }[] {
  const out: { start: number; count: number; materialIndex: number }[] = [];
  for (const g of groups) {
    for (let v = g.start; v < g.start + g.count; v += 3) {
      const materialIndex = faces.has(drawnToFace[v / 3]!) ? off : (g.materialIndex ?? 0);
      const last = out[out.length - 1];
      if (last && last.materialIndex === materialIndex && last.start + last.count === v) last.count += 3;
      else out.push({ start: v, count: 3, materialIndex });
    }
  }
  return out;
}

/**
 * One render of parts `o.parts` (every drawn part when left out), without the stored faces `o.without` of one of them, into
 * an RGBA8 target of `size` CSS pixels with depthMaterial(o.clip), read once with readRenderTargetPixels and unpacked. The
 * camera must be placed for the view (Viewport.placedCamera); `o.clip` is the scene's clip planes (ShipScene.clipPlanes),
 * which the renderer applies with localClippingEnabled.
 */
export function depthPicture(
  renderer: THREE.WebGLRenderer,
  scene: ShipScene,
  camera: THREE.Camera,
  size: readonly [number, number],
  o: { parts?: readonly number[]; clip?: readonly THREE.Plane[]; without?: { part: number; faces: ReadonlySet<number> } | null } = {},
): DepthPicture {
  const w = Math.max(1, Math.round(size[0]));
  const h = Math.max(1, Math.round(size[1]));
  const target = new THREE.WebGLRenderTarget(w, h, { type: THREE.UnsignedByteType, format: THREE.RGBAFormat, depthBuffer: true });
  const material = depthMaterial(o.clip ?? []);
  const hidden = new THREE.MeshBasicMaterial({ visible: false });
  const keep = o.parts ? new Set(o.parts) : null;
  // With one texture alone each part takes a material of its own, without its glass.
  const own: THREE.Material[] = [];
  const depthOf = (): THREE.Material => {
    if (!scene.only) return material;
    const m = scene.cutForPass(depthMaterial(o.clip ?? []));
    own.push(m);
    return m;
  };
  // Every drawn part takes the depth material for this one render; the ones left out are hidden.
  const restore: (() => void)[] = [];
  for (const id of scene.ids()) {
    const mesh = scene.object(id) as THREE.Mesh | null;
    if (!mesh) continue;
    const { material: was, visible } = mesh;
    restore.push(() => {
      mesh.material = was;
      mesh.visible = visible;
    });
    mesh.material = passMaterials(was, (i) => scene.seesThrough(id, i) || (scene.only && scene.glassLook(id, i)), depthOf(), hidden);
    // The game's side shows through, and hides nothing.
    mesh.visible = visible && (keep ? keep.has(id) : scene.gameSide(id) === null);
    const drawnToFace = o.without?.part === id && o.without.faces.size ? scene.drawnMaps(id)?.drawnToFace : undefined;
    if (o.without && drawnToFace) {
      const g = mesh.geometry;
      const groups = g.groups;
      const now = mesh.material;
      const list = Array.isArray(now) ? now : [now];
      g.groups = groupsWithout(Array.isArray(now) ? groups : [{ start: 0, count: 3 * drawnToFace.length }], drawnToFace, o.without.faces, list.length);
      mesh.material = [...list, hidden];
      restore.push(() => void (g.groups = groups));
    }
  }
  const bytes = new Uint8Array(w * h * 4);
  const before = renderer.getRenderTarget();
  const clear = renderer.getClearColor(new THREE.Color());
  const clearAlpha = renderer.getClearAlpha();
  try {
    renderer.setRenderTarget(target);
    renderer.setClearColor(new THREE.Color(1, 1, 1), 1); // packs to depth 1: nothing drawn
    renderer.clear(true, true, false);
    renderer.render(scene.root, camera);
    renderer.readRenderTargetPixels(target, 0, 0, w, h, bytes);
  } finally {
    renderer.setRenderTarget(before);
    renderer.setClearColor(clear, clearAlpha);
    for (const r of restore) r();
    target.dispose();
    material.dispose();
    for (const m of own) m.dispose();
    hidden.dispose();
  }
  // Each pixel's drawn depth along the view, worked out when first asked (row 0 of the target is the bottom).
  const drawn = new Float32Array(w * h).fill(NaN);
  const at = (x: number, y: number): number => {
    const k = (h - 1 - y) * w + x;
    let d = drawn[k]!;
    if (Number.isNaN(d)) {
      const o = 4 * k;
      d = bytes[o] === 255 && bytes[o + 1] === 255 && bytes[o + 2] === 255 && bytes[o + 3] === 255
        ? Infinity
        : alongView(camera, unpackDepth(bytes[o]!, bytes[o + 1]!, bytes[o + 2]!, bytes[o + 3]!));
      drawn[k] = d;
    }
    return d;
  };
  const project = projector(camera, [w, h]);
  const c = camera as THREE.PerspectiveCamera | THREE.OrthographicCamera;
  const view: DepthView = { ortho: 'isOrthographicCamera' in c && c.isOrthographicCamera, near: c.near, far: c.far };
  const planes = o.clip ?? [];
  return {
    sight: (points) => {
      const inView = pointsInSight(points.length, (i) => project(points[i]!), at, w, h, (along) => depthStep(view, along));
      // A point on the clipped-away side of a plane has nothing drawn over it, yet it isn't shown either: not in sight.
      return (i) => inView(i) && !planes.some((p) => p.distanceToPoint(new THREE.Vector3(...points[i]!)) < 0);
    },
  };
}

/**
 * The in-sight test on a read-back depth image, DOM-free. `screen(i)` gives point i's place in pixels of a w by h image
 * and its depth along the view, `drawn(x, y)` the depth drawn at pixel (x, y) (Infinity: nothing drawn).
 *
 * As Blender's selection buffer, which keeps one element per pixel, the nearest winning:
 * - A point is tested against its own pixel. It may lie behind what is drawn there by the depth pass's own precision
 *   (`step` at its depth, depthStep) plus the surface's change over a pixel (the largest step to the four pixels beside it that show something), since
 *   the pixel's centre is up to half a pixel from the point.
 * - A point that passes is still hidden when another that passes lies within a pixel of it on screen and nearer by more
 *   than that slack. This is what keeps a far point off a silhouette: where the near point sits on the outline, the
 *   pixel shows nothing, and only the near point's own depth tells the far one is behind.
 */
export function pointsInSight(
  count: number,
  screen: (i: number) => readonly [number, number, number],
  drawn: (x: number, y: number) => number,
  w: number,
  h: number,
  step: (along: number) => number,
): (i: number) => boolean {
  // Each point's place, slack and answers, worked out when first asked. Typed arrays, not maps: a box on a big part
  // asks about tens of thousands of points.
  const sx = new Float64Array(count);
  const sy = new Float64Array(count);
  const along = new Float64Array(count);
  const slack = new Float64Array(count);
  /** 0: not worked out; 1: behind the camera; 2: on screen, slack known; 3: in front of the camera but off screen. */
  const placed = new Uint8Array(count);
  /** The depth test alone: 0 not asked, 1 fails, 2 passes. */
  const depthOk = new Uint8Array(count);
  /** The answer: 0 not asked, 1 hidden, 2 in sight. */
  const answer = new Uint8Array(count);
  const place = (i: number): boolean => {
    if (placed[i] === 0) {
      const [x, y, d] = screen(i);
      if (!(d > 0)) {
        placed[i] = 1;
        return false;
      }
      if (!(x >= 0 && x < w && y >= 0 && y < h)) {
        placed[i] = 3;
        return false;
      }
      sx[i] = x;
      sy[i] = y;
      along[i] = d;
      // How far behind the depth drawn at its pixel the point may lie: the precision, and the largest change to a
      // pixel beside it that shows something.
      const px = Math.floor(x);
      const py = Math.floor(y);
      const d0 = drawn(px, py);
      let change = 0;
      if (Number.isFinite(d0)) {
        for (const [nx, ny] of [[px - 1, py], [px + 1, py], [px, py - 1], [px, py + 1]] as const) {
          if (nx < 0 || ny < 0 || nx >= w || ny >= h) continue;
          const dn = drawn(nx, ny);
          if (Number.isFinite(dn)) change = Math.max(change, Math.abs(dn - d0));
        }
      }
      slack[i] = step(d) + change;
      placed[i] = 2;
    }
    return placed[i] === 2;
  };
  const passesDepth = (i: number): boolean => {
    if (depthOk[i] === 0) depthOk[i] = place(i) && depthVisible(along[i]!, drawn(Math.floor(sx[i]!), Math.floor(sy[i]!)), slack[i]!) ? 2 : 1;
    return depthOk[i] === 2;
  };
  // The points by pixel, built the first time a point passes the depth test.
  let grid: Map<number, number[]> | null = null;
  const cells = (): Map<number, number[]> => {
    if (grid) return grid;
    grid = new Map();
    for (let i = 0; i < count; i++) {
      if (!place(i)) continue;
      const k = Math.floor(sy[i]!) * w + Math.floor(sx[i]!);
      const l = grid.get(k);
      if (l) l.push(i);
      else grid.set(k, [i]);
    }
    return grid;
  };
  /** Whether a point that passes the depth test, within a pixel of point i, is nearer than i by more than i's slack. */
  const outdone = (i: number): boolean => {
    const g = cells();
    const x0 = Math.floor(sx[i]!);
    const y0 = Math.floor(sy[i]!);
    const limit = along[i]! - slack[i]!;
    for (let y = y0 - 1; y <= y0 + 1; y++) {
      for (let x = x0 - 1; x <= x0 + 1; x++) {
        if (x < 0 || y < 0 || x >= w || y >= h) continue;
        for (const j of g.get(y * w + x) ?? []) {
          if (j === i || along[j]! >= limit || Math.abs(sx[j]! - sx[i]!) > 1 || Math.abs(sy[j]! - sy[i]!) > 1) continue;
          if (passesDepth(j)) return true;
        }
      }
    }
    return false;
  };
  return (i) => {
    if (!(i >= 0 && i < count)) return false;
    if (answer[i] === 0) {
      // Off screen there is no depth to read: the point counts as in sight, so an edge running off the view is still
      // picked by its part on screen (whose other end is tested), as in Blender.
      answer[i] = passesDepth(i) ? (outdone(i) ? 1 : 2) : placed[i] === 3 ? 2 : 1;
    }
    return answer[i] === 2;
  };
}
