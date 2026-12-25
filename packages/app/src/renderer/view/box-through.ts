// SPDX-License-Identifier: MIT
// Object mode's box select through faces, for X-Ray and wireframe (picksThrough): a box takes every shown, pickable part
// with a drawn triangle in it, whatever is in front of it, worked out on the CPU from the parts' triangles in world space.
// In solid shading the box stays the id pass's (id-pass.ts), which takes only what is in sight.
//
// A part is taken when its projected bounding box meets the rect and one of its triangles does: a corner in front of
// the camera lies in the rect, an edge crosses it, or the rect's center lies inside the projected triangle. A part whose
// box misses the rect costs eight projections. Edges are clipped at the camera's near plane, so a triangle reaching
// behind the camera is boxed by the part of it in front.
//
// Prior art: Blender's box select in X-Ray, which takes occluded elements; the projected triangle and rectangle overlap
// tests of a separating-axis check on the screen (corners in the rect, edges across it, the rect inside the triangle).
import * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import { picksThrough } from '../../shared/display-state';
import { partsInRect } from './id-pass';
import { drawnInView } from './picking';
import type { ShipScene } from './ship-scene';

const M = new THREE.Matrix4();
const INV = new THREE.Matrix4();

/**
 * The ids of `parts` with a drawn triangle inside `rect` ([x0, y0, x1, y1], CSS pixels from the canvas's top left,
 * either corner first) on a canvas of `size` CSS pixels, seen by `camera` (its matrices current), in the order given.
 * Each mesh's geometry is read through its matrixWorld, which must be current. `clear(id, look)` says a look's triangles
 * draw nothing (a fully clear image, a hidden face), so they are skipped. With `cut` (three.js planes, as
 * ShipScene.clipPlanes: the floor view, height cut and clipping box), a triangle counts only for the part of it the
 * planes keep, as only that is drawn. `glass` says that
 * drawn triangle `t` of a part is glass round the one texture that shows.
 */
export function partsInRectThrough(
  parts: readonly { id: number; mesh: THREE.Mesh }[],
  camera: THREE.Camera,
  size: readonly [number, number],
  rect: readonly [number, number, number, number],
  clear?: (id: number, look: number) => boolean,
  cut: readonly THREE.Plane[] = [],
  glass?: (id: number, t: number) => boolean,
): number[] {
  const [w, h] = size;
  const x0 = Math.min(rect[0], rect[2]), x1 = Math.max(rect[0], rect[2]);
  const y0 = Math.min(rect[1], rect[3]), y1 = Math.max(rect[1], rect[3]);
  if (!(w > 0 && h > 0) || x1 <= x0 || y1 <= y0) return [];
  const cx = (x0 + x1) / 2, cy = (y0 + y1) / 2;
  const view = new THREE.Matrix4().multiplyMatrices(camera.projectionMatrix, camera.matrixWorldInverse);
  const out: number[] = [];
  // One triangle's corners in clip space (x, y, z, w) and on the screen; reused for every triangle.
  const clip = new Float64Array(12);
  const sx = new Float64Array(3), sy = new Float64Array(3);
  const front = [false, false, false];
  const toScreen = (x: number, y: number, cw: number): [number, number] => [((x / cw + 1) / 2) * w, ((1 - y / cw) / 2) * h];
  const inRect = (x: number, y: number): boolean => x >= x0 && x <= x1 && y >= y0 && y <= y1;
  /** Whether segment (ax, ay)-(bx, by) meets the rect (Liang-Barsky). */
  const segmentMeets = (ax: number, ay: number, bx: number, by: number): boolean => {
    let t0 = 0, t1 = 1;
    const dx = bx - ax, dy = by - ay;
    for (const [p, q] of [[-dx, ax - x0], [dx, x1 - ax], [-dy, ay - y0], [dy, y1 - ay]] as const) {
      if (p === 0) {
        if (q < 0) return false;
        continue;
      }
      const r = q / p;
      if (p < 0) {
        if (r > t1) return false;
        if (r > t0) t0 = r;
      } else {
        if (r < t0) return false;
        if (r < t1) t1 = r;
      }
    }
    return t0 <= t1;
  };
  /** Edge i to j of the triangle, clipped at the near plane, meets the rect. */
  const edgeMeets = (i: number, j: number): boolean => {
    if (!front[i] && !front[j]) return false;
    if (front[i] && front[j]) return segmentMeets(sx[i]!, sy[i]!, sx[j]!, sy[j]!);
    const [a, b] = front[i] ? [i, j] : [j, i];
    const da = clip[4 * a + 2]! + clip[4 * a + 3]!, db = clip[4 * b + 2]! + clip[4 * b + 3]!;
    const t = da / (da - db);
    const lerp = (k: number): number => clip[4 * a + k]! + t * (clip[4 * b + k]! - clip[4 * a + k]!);
    const cw = lerp(3);
    if (!(cw > 0)) return false;
    const [qx, qy] = toScreen(lerp(0), lerp(1), cw);
    return segmentMeets(sx[a]!, sy[a]!, qx, qy);
  };
  const box = new THREE.Box3();
  const corner = new THREE.Vector4();
  for (const { id, mesh } of parts) {
    const g = mesh.geometry;
    if (!g.boundingBox) g.computeBoundingBox();
    const e = M.multiplyMatrices(view, mesh.matrixWorld).elements;
    // The projected bounding box: a part whose box misses the rect is done after eight projections. With a corner
    // behind the camera the projection can't bound the part, so its triangles are read.
    box.copy(g.boundingBox!);
    let bx0 = Infinity, bx1 = -Infinity, by0 = Infinity, by1 = -Infinity;
    let bounded = !box.isEmpty();
    for (let k = 0; k < 8 && bounded; k++) {
      corner.set(k & 1 ? box.max.x : box.min.x, k & 2 ? box.max.y : box.min.y, k & 4 ? box.max.z : box.min.z, 1).applyMatrix4(M);
      if (!(corner.w > 0) || corner.z < -corner.w) {
        bounded = false;
        break;
      }
      const [px, py] = toScreen(corner.x, corner.y, corner.w);
      bx0 = Math.min(bx0, px);
      bx1 = Math.max(bx1, px);
      by0 = Math.min(by0, py);
      by1 = Math.max(by1, py);
    }
    if (box.isEmpty() || (bounded && (bx1 < x0 || bx0 > x1 || by1 < y0 || by0 > y1))) continue;
    const pos = g.getAttribute('position') as THREE.BufferAttribute | undefined;
    if (!pos) continue;
    const a = pos.array as ArrayLike<number>;
    const index = g.index ? (g.index.array as ArrayLike<number>) : null;
    const count = index ? index.length : pos.count;
    const groups = g.groups.length ? g.groups : [{ start: 0, count, materialIndex: 0 }];
    // The cut planes in the mesh's own space, so its corners are tested as they are stored.
    const local = cut.map((pl) => pl.clone().applyMatrix4(INV.copy(mesh.matrixWorld).invert()));
    /** Whether the triangle with corners q (x, y, z three times, in the mesh's space) has a drawn point in the rect. */
    const triMeets = (q: ArrayLike<number>): boolean => {
      for (let c = 0; c < 3; c++) {
        const x = q[3 * c]!, y = q[3 * c + 1]!, z = q[3 * c + 2]!;
        const o = 4 * c;
        clip[o] = e[0]! * x + e[4]! * y + e[8]! * z + e[12]!;
        clip[o + 1] = e[1]! * x + e[5]! * y + e[9]! * z + e[13]!;
        clip[o + 2] = e[2]! * x + e[6]! * y + e[10]! * z + e[14]!;
        clip[o + 3] = e[3]! * x + e[7]! * y + e[11]! * z + e[15]!;
        front[c] = clip[o + 3]! > 0 && clip[o + 2]! >= -clip[o + 3]!;
        if (front[c]) {
          const [px, py] = toScreen(clip[o]!, clip[o + 1]!, clip[o + 3]!);
          sx[c] = px;
          sy[c] = py;
          if (inRect(px, py)) return true;
        }
      }
      if (edgeMeets(0, 1) || edgeMeets(1, 2) || edgeMeets(2, 0)) return true;
      return front[0] && front[1] && front[2] ? inTriangle(cx, cy, sx, sy) : false;
    };
    const tri = new Float64Array(9);
    let taken = false;
    for (const grp of groups) {
      if (taken) break;
      if (clear && grp.materialIndex !== undefined && clear(id, grp.materialIndex)) continue;
      const end = Math.min(count, grp.start + grp.count);
      for (let t = grp.start; t + 2 < end && !taken; t += 3) {
        if (glass?.(id, t / 3)) continue;
        for (let c = 0; c < 3; c++) {
          const v = 3 * (index ? index[t + c]! : t + c);
          tri[3 * c] = a[v]!;
          tri[3 * c + 1] = a[v + 1]!;
          tri[3 * c + 2] = a[v + 2]!;
        }
        if (!local.length) {
          taken = triMeets(tri);
          continue;
        }
        // Only what the cut keeps is drawn: the triangle clipped to the planes, then its pieces fanned out.
        const kept = clipPolygon(tri, local);
        for (let k = 1; k + 1 < kept.length / 3 && !taken; k++) {
          taken = triMeets([kept[0]!, kept[1]!, kept[2]!, kept[3 * k]!, kept[3 * k + 1]!, kept[3 * k + 2]!, kept[3 * k + 3]!, kept[3 * k + 4]!, kept[3 * k + 5]!]);
        }
      }
    }
    if (taken) out.push(id);
  }
  return out;
}

/**
 * The polygon `corners` (x, y, z each) clipped to the kept side (n·p + c ≥ 0) of every one of `planes`: its corners,
 * flat, none when nothing is kept (Sutherland-Hodgman).
 */
function clipPolygon(corners: ArrayLike<number>, planes: readonly THREE.Plane[]): number[] {
  let poly = Array.from(corners);
  for (const pl of planes) {
    const out: number[] = [];
    const n = poly.length / 3;
    const d = (i: number): number => pl.normal.x * poly[3 * i]! + pl.normal.y * poly[3 * i + 1]! + pl.normal.z * poly[3 * i + 2]! + pl.constant;
    for (let i = 0; i < n; i++) {
      const j = (i + 1) % n;
      const di = d(i), dj = d(j);
      if (di >= 0) out.push(poly[3 * i]!, poly[3 * i + 1]!, poly[3 * i + 2]!);
      if ((di >= 0) !== (dj >= 0)) {
        const f = di / (di - dj);
        for (let k = 0; k < 3; k++) out.push(poly[3 * i + k]! + f * (poly[3 * j + k]! - poly[3 * i + k]!));
      }
    }
    poly = out;
    if (!poly.length) break;
  }
  return poly;
}

/** Whether point (px, py) lies inside the triangle with corners (sx[i], sy[i]), either winding. */
function inTriangle(px: number, py: number, sx: Float64Array, sy: Float64Array): boolean {
  const side = (i: number, j: number): number => (sx[j]! - sx[i]!) * (py - sy[i]!) - (sy[j]! - sy[i]!) * (px - sx[i]!);
  const d0 = side(0, 1), d1 = side(1, 2), d2 = side(2, 0);
  return (d0 >= 0 && d1 >= 0 && d2 >= 0) || (d0 <= 0 && d1 <= 0 && d2 <= 0);
}

/**
 * Object mode's box: the parts `rect` takes in the view as the display mode has it. Under picksThrough (X-Ray,
 * wireframe), every shown part with a drawn triangle in it (partsInRectThrough); in solid shading, the parts with a pixel
 * in sight there (id-pass.ts's partsInRect, which needs WebGL: none without it). Parts in `skip` (locked ones, those
 * outside local view) and parts not drawn (hidden) are never taken.
 */
export function partsInView(
  gl: THREE.WebGLRenderer | null,
  scene: ShipScene,
  camera: THREE.Camera,
  size: readonly [number, number],
  rect: readonly [number, number, number, number],
  skip: ReadonlySet<number>,
): number[] {
  const through = picksThrough(scene.display);
  // The game's side shows through the ship, so a box takes it as in X-Ray, and it keeps the box from nothing else.
  const game = scene.ids().filter((id) => scene.gameSide(id) !== null);
  const seen = through || !gl ? [] : partsInRect(gl, scene, camera, rect, game.length ? new Set([...skip, ...game]) : skip);
  if (!through && !game.length) return seen;
  scene.root.updateMatrixWorld(true);
  const parts: { id: number; mesh: THREE.Mesh }[] = [];
  for (const id of through ? scene.ids() : game) {
    const mesh = scene.object(id);
    if (!skip.has(id) && mesh instanceof THREE.Mesh && drawnInView(mesh)) parts.push({ id, mesh });
  }
  return [...seen, ...partsInRectThrough(parts, camera, size, rect, (id, look) => scene.seesThrough(id, look), scene.clipPlanes(), scene.only ? (id, t) => scene.glass(id, scene.drawnMaps(id)?.drawnToFace[t] ?? -1) : undefined)];
}
