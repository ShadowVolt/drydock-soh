// SPDX-License-Identifier: MIT
// An axis with limits in the view, a hinge that turns so far or a slide that goes so far: what a drag of its arc's or
// arrow's end sets, and the edge or round loop a click names for a hinge line. Landing gear is one user of these
// (gear-view.ts). No DOM.
//
// Prior art: Blender's rotate and translate gizmos, and Onshape's revolute mate, whose limits are drawn on the shape and
// dragged there.
import * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import { toSegment } from './handles';

type Px = readonly [number, number];
export type Project = (p: api.Vec3) => Px;

/** A turn about the line through `at` along `axis`, counterclockwise seen from the end the axis points to. */
export interface Hinge {
  readonly kind: 'hinge';
  readonly at: api.Vec3;
  readonly axis: api.Vec3;
  readonly angleDeg: number;
}
export interface Slide {
  readonly kind: 'slide';
  readonly by: api.Vec3;
}
export type AxisLimit = Hinge | Slide;

/** How close on screen a press must be to an arc's or arrow's end, or to an edge, to take it. */
export const AXIS_HIT_PX = 8;
/** How far from where it was a drag looks for the angle under the pointer, degrees, and its steps. */
const SEARCH_DEG = 90;
const SEARCH_STEP_DEG = 0.5;
/** Faces whose normals are this close (cosine) lie in one flat side: about one degree. */
const FLAT_COS = 0.99985;
/** Corners this near each other are one, ft. */
const WELD_FT = 1e-4;

export type Segment = readonly [api.Vec3, api.Vec3];

// ------------------------------------------------------------------ drags

/**
 * The angle, degrees, whose point `circle(angle)` lies nearest `px` on screen, searched round `near` so that the drag
 * follows the pointer through more than a half turn and doesn't jump where the circle is seen nearly edge-on.
 */
export function angleNear(circle: (deg: number) => api.Vec3, project: Project, px: Px, near: number): number {
  let best = near;
  let bestD = Infinity;
  for (let d = near - SEARCH_DEG; d <= near + SEARCH_DEG; d += SEARCH_STEP_DEG) {
    const q = project(circle(d));
    const far = Math.hypot(q[0] - px[0], q[1] - px[1]);
    // On a tie (both sides of an edge-on circle) the angle nearest the last one.
    if (far < bestD - 0.5 || (far < bestD + 0.5 && Math.abs(d - near) < Math.abs(best - near))) {
      best = d;
      bestD = Math.min(bestD, far);
    }
  }
  return best;
}

/** `deg` as a drag sets it: whole degrees, Ctrl in steps of 5, Shift in tenths. */
export function snapAngle(deg: number, mods: { shift: boolean; ctrl: boolean }): number {
  const step = mods.ctrl ? 5 : mods.shift ? 0.1 : 1;
  return Math.round(deg / step) * step;
}

/**
 * Hinge `m` turned to `deg` of its own axis: a drag past 0 turns the axis round, as the record keeps angles over 0; no
 * turn is left at less than 1 degree or more than 360.
 */
export function hingeAt<H extends Hinge>(m: H, deg: number): H {
  const angleDeg = Math.min(360, Math.max(1, Math.abs(deg)));
  const axis = deg < 0 ? (m.axis.map((v) => (v === 0 ? 0 : -v)) as unknown as api.Vec3) : m.axis;
  return { ...m, axis, angleDeg };
}

/** Slide `m` made `ft` long along its own direction; negative turns it round, and it never comes to nothing. */
export function slideAt<S extends Slide>(m: S, ft: number): S {
  const len = Math.hypot(...m.by);
  const want = Math.abs(ft) < 0.01 ? (ft < 0 ? -0.01 : 0.01) : ft;
  return { ...m, by: m.by.map((v) => (v === 0 ? 0 : (v / len) * want)) as unknown as api.Vec3 };
}

// ------------------------------------------------------------------ picks

/** The nearest triangle of `position` (nine numbers each) that `ray` meets from the front, or null. */
export function triangleHit(position: Float32Array, ray: THREE.Ray): number | null {
  const [a, b, c, hit] = [new THREE.Vector3(), new THREE.Vector3(), new THREE.Vector3(), new THREE.Vector3()];
  let best: number | null = null;
  let near = Infinity;
  for (let i = 0; i * 9 + 8 < position.length; i++) {
    a.fromArray(position, i * 9);
    b.fromArray(position, i * 9 + 3);
    c.fromArray(position, i * 9 + 6);
    if (!ray.intersectTriangle(a, b, c, true, hit)) continue;
    const d = hit.distanceTo(ray.origin);
    if (d < near) {
      near = d;
      best = i;
    }
  }
  return best;
}

/**
 * A drawing's flat sides and their outlines, for the pick of a hinge: an edge between two faces of one flat side
 * (a quad's diagonal, a cap's fan) is not offered.
 */
export class Outlines {
  private readonly tris: api.Vec3[][] = [];
  private readonly side: number[] = [];
  /** By flat side, the edges round it. */
  private readonly rims: Segment[][] = [];
  private readonly position: Float32Array;

  constructor(drawing: { readonly position: Float32Array }) {
    const p = (this.position = drawing.position);
    const ids = new Map<string, number>();
    const id = (c: api.Vec3): number => {
      const k = c.map((x) => Math.round(x / WELD_FT)).join();
      let n = ids.get(k);
      if (n === undefined) ids.set(k, (n = ids.size));
      return n;
    };
    const normals: THREE.Vector3[] = [];
    /** By an edge's two corners, the triangles on it. */
    const on = new Map<string, number[]>();
    const keys: string[][] = [];
    for (let i = 0; i + 8 < p.length; i += 9) {
      const c = [0, 3, 6].map((k): api.Vec3 => [p[i + k]!, p[i + k + 1]!, p[i + k + 2]!]);
      const t = this.tris.push(c) - 1;
      const [a, b, d] = c.map((x) => new THREE.Vector3(...(x as [number, number, number])));
      normals.push(b!.sub(a!).cross(d!.sub(a!)).normalize());
      const n = c.map(id);
      keys.push([0, 1, 2].map((k) => [n[k]!, n[(k + 1) % 3]!].sort((x, y) => x - y).join('-')));
      for (const k of keys[t]!) on.set(k, [...(on.get(k) ?? []), t]);
    }
    for (let t = 0; t < this.tris.length; t++) {
      if (this.side[t] !== undefined) continue;
      const s = this.rims.length;
      const rim: Segment[] = [];
      this.rims.push(rim);
      this.side[t] = s;
      const open = [t];
      while (open.length) {
        const at = open.pop()!;
        keys[at]!.forEach((k, e) => {
          const flat = on.get(k)!.filter((u) => u !== at && normals[u]!.dot(normals[at]!) > FLAT_COS);
          for (const u of flat) {
            if (this.side[u] !== undefined) continue;
            this.side[u] = s;
            open.push(u);
          }
          if (!flat.length) rim.push([this.tris[at]![e]!, this.tris[at]![(e + 1) % 3]!]);
        });
      }
    }
  }

  /**
   * What a click at `px` along `ray` names: the edge within AXIS_HIT_PX of it, else every edge round the flat side under
   * it (a round end: the hinge through its middle), else nothing.
   */
  at(ray: THREE.Ray, project: Project, px: Px): readonly Segment[] | null {
    const tri = triangleHit(this.position, ray);
    const side = tri === null ? null : this.side[tri]!;
    const rim = side === null ? this.rims.flat() : this.rims[side]!;
    let best: Segment | null = null;
    let bestD = AXIS_HIT_PX;
    for (const s of rim) {
      const d = toSegment(px, project(s[0]), project(s[1]));
      if (d <= bestD) {
        bestD = d;
        best = s;
      }
    }
    if (best) return [best];
    return side === null ? null : rim;
  }
}

/** The elements a question about a hinge line (core's gearHinge) reads for `edges`. */
export const edgeElements = (edges: readonly Segment[]): api.MeshElements => ({ edges: edges.map(([a, b]) => ({ a, b })) });
