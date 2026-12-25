// SPDX-License-Identifier: MIT
// The measure tool, as Blender's Measure tool and SketchUp's Tape Measure and Protractor: a drag, or two clicks, give a
// distance, a third click gives the angle at the second, Ctrl snaps to a point, an edge or a picture's corner, and over
// empty ground to the grid. A point over nothing lands on the ground (z = 0), else on the plane through the orbit
// target facing the camera, as Blender's ruler does. The numbers are core's
// measureDesign, the body of Claude's measure tool, so the user and Claude read the same values. Nothing is stored and
// no undo step is made. No DOM here.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { topologyOf } from './edit-selection';
import { noAnswer } from '../core-log';
import type { Welded } from '../../shared/packed-topology';

type Px = readonly [number, number];

/** How close on screen a snap must be: 12 px, as edit mode picks. */
export const SNAP_PX = 12;

export class MeasureTool {
  private list: api.Vec3[] = [];

  /** The picked points, at most three: from, to, then the angle's far end with `to` as the corner. */
  get points(): readonly api.Vec3[] {
    return this.list;
  }

  /** A click: null (nothing under the pointer) keeps the points, so a stray click loses nothing; a fourth click starts over from it. */
  click(p: api.Vec3 | null): void {
    if (p === null) return;
    if (this.list.length >= 3) this.list = [[p[0], p[1], p[2]]];
    else this.list = [...this.list, [p[0], p[1], p[2]]];
  }

  /** A drag: from the press's point to the release's (or the pointer's, while it runs), in place of what was there. */
  drag(from: api.Vec3, to: api.Vec3): void {
    this.list = [[from[0], from[1], from[2]], [to[0], to[1], to[2]]];
  }

  clear(): void {
    this.list = [];
  }

  /**
   * measureDesign's facts for the points so far: none, a distance, or a distance and the angle at the second point.
   * The angle is left out when core refuses it (two of the points in one place); null too when there is no distance.
   */
  facts(d: api.Design): api.MeasureFacts | null {
    const [a, b, c] = this.list;
    if (!a || !b) return null;
    let leg: api.MeasureFacts;
    try {
      leg = api.measureDesign(d, { from: a, to: b });
    } catch (err) {
      noAnswer('the measured distance', err);
      return null;
    }
    if (!c) return leg;
    try {
      const angle = api.measureDesign(d, { from: a, to: c, corner: b }).angle;
      return angle ? { ...leg, angle } : leg;
    } catch (err) {
      noAnswer('the measured angle', err);
      return leg;
    }
  }
}

const dist2 = (a: readonly [number, number], b: readonly [number, number]): number => (a[0] - b[0]) ** 2 + (a[1] - b[1]) ** 2;

/** Where a ray from `origin` along `dir` meets the ground (z = 0) ahead of it; null when it never does. */
export function groundAt(origin: readonly number[], dir: readonly number[]): api.Vec3 | null {
  const dz = dir[2]!;
  if (Math.abs(dz) < 1e-12) return null;
  const t = -origin[2]! / dz;
  if (!(t > 0) || !Number.isFinite(t)) return null;
  return [origin[0]! + t * dir[0]!, origin[1]! + t * dir[1]!, 0];
}

/**
 * Where a ray meets the plane through `target` square to `toward` (the camera's back vector), ahead of the ray; null
 * when it runs along the plane or away from it.
 */
export function facingAt(origin: readonly number[], dir: readonly number[], target: readonly number[], toward: readonly number[]): api.Vec3 | null {
  const dn = dir[0]! * toward[0]! + dir[1]! * toward[1]! + dir[2]! * toward[2]!;
  if (Math.abs(dn) < 1e-12) return null;
  const t = ((target[0]! - origin[0]!) * toward[0]! + (target[1]! - origin[1]!) * toward[1]! + (target[2]! - origin[2]!) * toward[2]!) / dn;
  if (!(t >= 0) || !Number.isFinite(t)) return null;
  return [origin[0]! + t * dir[0]!, origin[1]! + t * dir[1]!, origin[2]! + t * dir[2]!];
}

/**
 * Ground point `p` snapped to the grid of `step` feet, as Blender's increment snap: always the nearest crossing, however
 * far the pointer is from it, so lengths between two snapped points come out a whole number of steps.
 */
export function gridSnap(p: api.Vec3, step: number): api.Vec3 {
  return [Math.round(p[0] / step) * step, Math.round(p[1] / step) * step, 0];
}

/** Where a pointer over no part or picture lands: the ground point, else the target plane's, and the grid step. */
export interface EmptyLanding {
  ground: api.Vec3 | null;
  facing: api.Vec3 | null;
  step: number;
}

/**
 * Where a click lands: with Ctrl held, the nearest point of a Hull or Mesh part (the caller's `near.points`, from the
 * parts whose screen box comes near the pointer), else the nearest point on the nearest edge, else a reference plane's
 * corner or centre, each within 12 px on screen. That works from empty space too, as Blender's and SketchUp's snaps do.
 * Without Ctrl, or with nothing that near, the surface point under the pointer (the part's face, or a shown reference
 * plane in front of it). Over neither, `empty`: the ground point, snapped to the grid with Ctrl, else the target plane's
 * point. Null only when all of them fail.
 */
export function measurePoint(
  hit: { part: number; point: api.Vec3; face: number } | { plane: string; point: api.Vec3 } | null,
  snap: boolean,
  near: { points: readonly api.Vec3[]; edges: readonly (readonly [api.Vec3, api.Vec3])[]; planeMarks: readonly api.Vec3[] },
  project: (p: api.Vec3) => readonly [number, number],
  px: readonly [number, number],
  empty: EmptyLanding | null = null,
): api.Vec3 | null {
  const surface: api.Vec3 | null = hit ? [hit.point[0], hit.point[1], hit.point[2]] : null;
  const fallback = (): api.Vec3 | null => {
    if (surface) return surface;
    if (!empty) return null;
    if (empty.ground) return snap ? gridSnap(empty.ground, empty.step) : [...empty.ground];
    return empty.facing ? [...empty.facing] : null;
  };
  if (!snap) return fallback();
  const r2 = SNAP_PX * SNAP_PX;
  const nearest = (list: readonly api.Vec3[]): api.Vec3 | null => {
    let best: api.Vec3 | null = null;
    let bestD = r2;
    for (const p of list) {
      const d = dist2(project(p), px);
      if (d <= bestD) [best, bestD] = [p, d];
    }
    return best ? [best[0], best[1], best[2]] : null;
  };
  const point = nearest(near.points);
  if (point) return point;
  // The nearest edge on screen, and the point along it under the pointer.
  let onEdge: api.Vec3 | null = null;
  let bestD = r2;
  for (const [a, b] of near.edges) {
    const sa = project(a);
    const sb = project(b);
    const ex = sb[0] - sa[0];
    const ey = sb[1] - sa[1];
    const len2 = ex * ex + ey * ey;
    const t = len2 === 0 ? 0 : Math.min(1, Math.max(0, ((px[0] - sa[0]) * ex + (px[1] - sa[1]) * ey) / len2));
    const d = dist2([sa[0] + t * ex, sa[1] + t * ey], px);
    if (d <= bestD) {
      bestD = d;
      onEdge = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1]), a[2] + t * (b[2] - a[2])];
    }
  }
  if (onEdge) return onEdge;
  return nearest(near.planeMarks) ?? fallback();
}

/**
 * Whether a part with world box `box` can hold a snap for a pointer at `px`: its screen box, from the eight corners,
 * comes within 12 px. A box with a corner behind the eye can't be put on screen that way, so it counts.
 */
export function boxNearPointer(
  box: { min: api.Vec3; max: api.Vec3 },
  project: (p: api.Vec3) => readonly [number, number],
  inFront: (p: api.Vec3) => boolean,
  px: readonly [number, number],
): boolean {
  let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
  for (let i = 0; i < 8; i++) {
    const c: api.Vec3 = [(i & 1 ? box.max : box.min)[0], (i & 2 ? box.max : box.min)[1], (i & 4 ? box.max : box.min)[2]];
    if (!inFront(c)) return true;
    const [x, y] = project(c);
    [x0, y0, x1, y1] = [Math.min(x0, x), Math.min(y0, y), Math.max(x1, x), Math.max(y1, y)];
  }
  return px[0] >= x0 - SNAP_PX && px[0] <= x1 + SNAP_PX && px[1] >= y0 - SNAP_PX && px[1] <= y1 + SNAP_PX;
}

/**
 * What Ctrl's snap may land on for a press at `px`, for measurePoint: of `parts` (the Hull and Mesh parts) whose screen
 * box comes near the pointer (boxNearPointer), each point within 12 px on screen and each edge passing within 12 px; and
 * each shown reference plane's marks within 12 px. All of them go to `sight` in one call (the point along each edge
 * nearest the pointer standing for its edge), and only those it keeps in sight are returned, so the caller makes one
 * depth render per press however many there are. With none, `sight` isn't called. Parts in `skip` give none: the
 * hidden parts and those outside local view (part-flags.ts snapSkip). A locked part stays a snap target, as in Blender.
 */
export function measureCandidates(o: {
  /** `weld`: the part's welded view, asked only of those near the pointer; of `faces` when left out. */
  parts: readonly { id: number; faces?: readonly api.Face[]; weld?: () => Welded; box: { min: api.Vec3; max: api.Vec3 } }[];
  skip: ReadonlySet<number>;
  references: readonly api.ReferencePlane[];
  px: Px;
  project: (p: api.Vec3) => Px;
  inFront: (p: api.Vec3) => boolean;
  sight: (points: readonly api.Vec3[]) => (i: number) => boolean;
}): { points: api.Vec3[]; edges: [api.Vec3, api.Vec3][]; planeMarks: api.Vec3[] } {
  const { px, project, inFront } = o;
  const r2 = SNAP_PX * SNAP_PX;
  const close = (q: api.Vec3): boolean => inFront(q) && dist2(project(q), px) <= r2;
  const points: api.Vec3[] = [];
  const edges: [api.Vec3, api.Vec3][] = [];
  const edgeAt: api.Vec3[] = [];
  const marks: api.Vec3[] = [];
  for (const part of o.parts) {
    if (o.skip.has(part.id) || !boxNearPointer(part.box, project, inFront, px)) continue;
    const t = part.weld ? part.weld() : topologyOf(part.faces ?? []);
    for (const q of t.points) if (close(q as api.Vec3)) points.push(q as api.Vec3);
    for (const [i, j] of t.edges) {
      const a = t.points[i]! as api.Vec3;
      const b = t.points[j]! as api.Vec3;
      const sa = project(a);
      const sb = project(b);
      const ex = sb[0] - sa[0];
      const ey = sb[1] - sa[1];
      const l2 = ex * ex + ey * ey;
      const k = l2 === 0 ? 0 : Math.min(1, Math.max(0, ((px[0] - sa[0]) * ex + (px[1] - sa[1]) * ey) / l2));
      if (dist2([sa[0] + k * ex, sa[1] + k * ey], px) > r2) continue;
      const on: api.Vec3 = [a[0] + k * (b[0] - a[0]), a[1] + k * (b[1] - a[1]), a[2] + k * (b[2] - a[2])];
      if (!inFront(on)) continue;
      edges.push([a, b]);
      edgeAt.push(on);
    }
  }
  for (const p of o.references) {
    if (!p.shown) continue;
    for (const q of planeMarks(p)) if (close(q)) marks.push(q);
  }
  const all = [...points, ...edgeAt, ...marks];
  if (all.length === 0) return { points: [], edges: [], planeMarks: [] };
  const seen = o.sight(all);
  const e0 = points.length;
  const m0 = e0 + edgeAt.length;
  return {
    points: points.filter((_, i) => seen(i)),
    edges: edges.filter((_, i) => seen(e0 + i)),
    planeMarks: marks.filter((_, i) => seen(m0 + i)),
  };
}

/** A reference plane's corners and centre, where Ctrl snaps on it. */
export function planeMarks(p: api.ReferencePlane): api.Vec3[] {
  const o = p.origin;
  const hu = p.widthFt / 2;
  const hv = p.heightFt / 2;
  const at = (a: number, b: number): api.Vec3 => [0, 1, 2].map((i) => o[i]! + a * p.u[i]! + b * p.v[i]!) as unknown as api.Vec3;
  return [at(0, 0), at(-hu, -hv), at(hu, -hv), at(hu, hv), at(-hu, hv)];
}

/**
 * What the status bar says when a click found no point: a plain click points to Ctrl's snap; a Ctrl click, which has
 * already tried it, says there was nothing near enough to snap to.
 */
export function missedText(ctrl: boolean): string {
  return ctrl ? TEXT.measure.missedSnap : TEXT.measure.missed;
}
