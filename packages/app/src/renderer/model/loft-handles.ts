// SPDX-License-Identifier: MIT
// A form's handles in the 3D view while it is new: each cross-section's ring, dragged along the form, moves it; the dots on its sides set the width,
// those on its top and bottom the height, and the one in its middle the height of its middle. Shift gives fine steps and Ctrl puts the value on the grid,
// as in Blender's transforms. A drag moves its value by the pointer's travel along the handle's own direction on screen, so it works in any view where
// that direction shows. The layout, the hit test and the drag's sums need no DOM.
import type * as api from '@drydock-soh/core/api';
import { snapTo } from '../../shared/grid-snap';
import { ACROSS_UP, ALONG, fromShip, inShip, LEAST_FT, movedSection, resized, ringOf, shifted, sizeOf, toShip } from './form/form-shape';
import type { Reach } from './form/form-state';

/** How close on screen a press must be to a dot or a ring to take it. */
export const LOFT_HIT_PX = 8;
/** A handle whose direction moves less than this many pixels a foot on screen points at the camera and is not offered. */
const MIN_PX_PER_FT = 1e-3;

/** What a press took: a cross-section's ring, its middle dot, a side dot or a top (or bottom, sign -1) dot. */
export interface LoftGrab {
  kind: 'ring' | 'centre' | 'side' | 'top';
  index: number;
  sign: 1 | -1;
}

type Px = readonly [number, number];

/** The place in the ship of a section's (across, up) at `along` the form. */
function world(f: api.FormShape, along: number, across: number, up: number): api.Vec3 {
  const [a, u] = ACROSS_UP[f.axis];
  const p: [number, number, number] = [0, 0, 0];
  [p[a], p[u], p[ALONG[f.axis]]] = [across, up, along];
  return inShip(f, p);
}

/** The dots of cross-section `i`: its middle, its two sides (+ then -) and its top and bottom. */
export function sectionHandles(f: api.FormShape, i: number): { centre: api.Vec3; side: [api.Vec3, api.Vec3]; top: [api.Vec3, api.Vec3] } {
  const { at } = f.sections[i]!;
  const s = sizeOf(f, i);
  return {
    centre: world(f, at, s.center, s.middle),
    side: [world(f, at, s.center + s.width / 2, s.middle), world(f, at, s.center - s.width / 2, s.middle)],
    top: [world(f, at, s.center, s.middle + s.height / 2), world(f, at, s.center, s.middle - s.height / 2)],
  };
}

/** Cross-section `i`'s ring in the ship. */
export const ringWorld = (f: api.FormShape, i: number): api.Vec3[] => ringOf(f, f.sections[i]!).map((p) => inShip(f, p));

/** Where grab `g`'s dot is (a ring's: its cross-section's middle). */
export function handlePoint(f: api.FormShape, g: LoftGrab): api.Vec3 {
  const h = sectionHandles(f, g.index);
  return g.kind === 'side' ? h.side[g.sign === 1 ? 0 : 1] : g.kind === 'top' ? h.top[g.sign === 1 ? 0 : 1] : h.centre;
}

const dist = (a: Px, b: Px): number => Math.hypot(a[0] - b[0], a[1] - b[1]);

function toSegment(p: Px, a: Px, b: Px): number {
  const dx = b[0] - a[0];
  const dy = b[1] - a[1];
  const l2 = dx * dx + dy * dy;
  const t = l2 === 0 ? 0 : Math.max(0, Math.min(1, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2));
  return Math.hypot(p[0] - (a[0] + t * dx), p[1] - (a[1] + t * dy));
}

/**
 * The dot or ring under `px`, or null: the nearest dot within LOFT_HIT_PX first, then the nearest ring outline within
 * it. `project` puts a world point on screen.
 */
export function loftHandleAt(f: api.FormShape, project: (p: api.Vec3) => Px, px: Px): LoftGrab | null {
  let best: LoftGrab | null = null;
  let bestD = LOFT_HIT_PX;
  const take = (g: LoftGrab, at: number): void => {
    if (at <= bestD && (best === null || at < bestD)) {
      best = g;
      bestD = at;
    }
  };
  f.sections.forEach((_, i) => {
    const h = sectionHandles(f, i);
    take({ kind: 'centre', index: i, sign: 1 }, dist(project(h.centre), px));
    h.side.forEach((p, k) => take({ kind: 'side', index: i, sign: k === 0 ? 1 : -1 }, dist(project(p), px)));
    h.top.forEach((p, k) => take({ kind: 'top', index: i, sign: k === 0 ? 1 : -1 }, dist(project(p), px)));
  });
  if (best) return best;
  f.sections.forEach((_, i) => {
    const ring = ringWorld(f, i).map(project);
    for (let k = 0; k < ring.length; k++) take({ kind: 'ring', index: i, sign: 1 }, toSegment(px, ring[k]!, ring[(k + 1) % ring.length]!));
  });
  return best;
}

/** The way in the ship a grab's value grows along: the form's own for a ring, up for the middle dot, outward for a side or top dot. */
export function grabDirection(f: api.FormShape, g: LoftGrab): api.Vec3 {
  const o = world(f, 0, 0, 0);
  const to = g.kind === 'ring' ? world(f, 1, 0, 0) : g.kind === 'centre' ? world(f, 0, 0, 1) : g.kind === 'side' ? world(f, 0, g.sign, 0) : world(f, 0, 0, g.sign);
  return [to[0] - o[0], to[1] - o[1], to[2] - o[2]];
}

/**
 * How many feet along `dir` a pointer move from `from` to `to` (screen pixels) is, for a handle at world point `at`:
 * the move's share along `dir`'s line on screen, a tenth of it with `fine` (Shift). Null when `dir` points at the camera.
 */
export function dragAlong(project: (p: api.Vec3) => Px, at: api.Vec3, dir: api.Vec3, from: Px, to: Px, fine: boolean): number | null {
  const a = project(at);
  const b = project([at[0] + dir[0], at[1] + dir[1], at[2] + dir[2]]);
  const sx = b[0] - a[0];
  const sy = b[1] - a[1];
  const l2 = sx * sx + sy * sy;
  if (!(l2 > MIN_PX_PER_FT * MIN_PX_PER_FT)) return null;
  const ft = ((to[0] - from[0]) * sx + (to[1] - from[1]) * sy) / l2;
  return fine ? ft / 10 : ft;
}

/** What grab `g` sets, as the ship has it: how far along the section stands, the height of its middle, its width, or its height. */
export function grabbedValue(f: api.FormShape, g: LoftGrab): number {
  const s = sizeOf(f, g.index);
  if (g.kind === 'ring') return toShip(f, ALONG[f.axis], f.sections[g.index]!.at);
  return g.kind === 'centre' ? toShip(f, ACROSS_UP[f.axis][1], s.middle) : g.kind === 'side' ? s.width : s.height;
}

/**
 * The form with grab `g` moved `ft` feet along its direction from where `start` had it. A section never goes past its neighbors; a width and
 * a height grow to both sides, and stay at least 1 cm. With `snap` (Ctrl) the value lands on the grid `step` (a tenth of it with `fine` too).
 */
export function draggedBy(start: api.FormShape, g: LoftGrab, ft: number, reach: Reach, o: { snap?: boolean; fine?: boolean; step?: number }): api.FormShape {
  const step = (o.step ?? 1) / (o.fine ? 10 : 1);
  const snap = (v: number): number => (o.snap ? snapTo(v, step) : v);
  const [up, along] = [ACROSS_UP[start.axis][1], ALONG[start.axis]];
  if (g.kind === 'ring') return movedSection(start, g.index, fromShip(start, along, snap(toShip(start, along, start.sections[g.index]!.at + ft))));
  const s = sizeOf(start, g.index);
  if (g.kind === 'centre') return shifted(start, g.index, [0, fromShip(start, up, snap(toShip(start, up, s.middle + ft))) - s.middle], reach);
  if (g.kind === 'side') return resized(start, g.index, 'width', Math.max(LEAST_FT, snap(s.width + 2 * ft)), reach);
  const taller = resized(start, g.index, 'height', Math.max(LEAST_FT, snap(s.height + 2 * ft)), reach);
  return shifted(taller, g.index, [0, s.middle - sizeOf(taller, g.index).middle], reach);
}

/**
 * Where along the form a click lands: the pointer's ray meets the plane through the form's middle line that faces the camera most, and the place along
 * the form is read there. In a side or top view that is the pointer's place whatever the depth. Null for a ray along the form.
 */
export function alongAtRay(f: api.FormShape, origin: api.Vec3, dir: api.Vec3): number | null {
  const s = sizeOf(f, 0);
  const o = world(f, 0, s.center, s.middle), e = world(f, 1, s.center, s.middle);
  const way: api.Vec3 = [e[0] - o[0], e[1] - o[1], e[2] - o[2]];
  const dot = (a: api.Vec3, b: api.Vec3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
  const long = Math.sqrt(dot(dir, dir));
  if (!(long > 0)) return null;
  const by = dot(dir, way);
  const face: api.Vec3 = [dir[0] - by * way[0], dir[1] - by * way[1], dir[2] - by * way[2]];
  const across = dot(dir, face);
  if (!(across > 1e-12 * long * long)) return null;
  const t = dot([o[0] - origin[0], o[1] - origin[1], o[2] - origin[2]], face) / across;
  return dot([origin[0] + t * dir[0] - o[0], origin[1] + t * dir[1] - o[1], origin[2] + t * dir[2] - o[2]], way);
}
