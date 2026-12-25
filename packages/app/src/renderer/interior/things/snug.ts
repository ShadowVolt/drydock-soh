// SPDX-License-Identifier: MIT
// A thing that is put down, by dragging it or from the shelf, settles beside what stands there already: neighbors.ts says what it catches on, and this has the boxes for it, in the
// axes of the surface it is on: the other things of the room, the room's own walls, and its floor, whose middle is the room's. It works on any flat stretch of a surface, whichever
// way that leans; in a ring each stretch has its own axes.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { isFound } from '../../../shared/interior-protocol';
import { noAnswer } from '../../core-log';
import type { InteriorDeps } from '../deps';
import { column, cross, dot, INK, into, plus, size, Sketchpad } from '../draw';
import { SNAP_PX } from '../snaps';
import type { Landing } from './at-pointer';
import { catches, type Caught } from './neighbors';

/** Nothing farther away than this is looked at, in feet. */
const ROUND_FT = 40;
/** A wall this straight in the surface's axes is one to stand against. */
const STRAIGHT_FT = 0.02;

/** A run of points, three numbers each. */
export type Points = ArrayLike<number>;

const across = (v: api.Vec3, n: api.Vec3): api.Vec3 | null => {
  const w = plus(v, n, -dot(v, n));
  const l = size(w);
  return l < 1e-3 ? null : [w[0] / l, w[1] / l, w[2] / l];
};
const frameOf = (x: api.Vec3, y: api.Vec3, z: api.Vec3, o: api.Vec3): api.Mat4 => [x[0], y[0], z[0], o[0], x[1], y[1], z[1], o[1], x[2], y[2], z[2], o[2], 0, 0, 0, 1];

/**
 * The axes things line up along on a surface: z out of it; on a wall y goes up it, elsewhere x goes along the room's own as far as that lies in it. Its origin is the same for
 * every place of one plane.
 */
export function surfaceFrame(d: Pick<InteriorDeps, 'host'>, l: Pick<Landing, 'room' | 'on' | 'at' | 'normal' | 'up'>): api.Mat4 {
  const z = l.normal;
  const f = l.room !== null && !isFound(l.room) ? d.host().companion.rooms?.rooms[l.room]?.frame : undefined;
  const upward = Math.abs(dot(z, l.up)) < Math.SQRT1_2 ? across(l.up, z) : null;
  const own: readonly api.Vec3[] = f ? [column(f, 0), column(f, 1)] : [];
  const x = upward ? cross(upward, z) : [...own, [1, 0, 0] as api.Vec3, [0, 1, 0] as api.Vec3].map((v) => across(v, z)).find((v) => v !== null)!;
  return frameOf(x, cross(z, x), z, plus([0, 0, 0], z, dot(l.at, z)));
}

/** The box round some points in the axes of a frame; null for none. */
export function boxIn(frame: api.Mat4, points: Points): api.Box | null {
  const min: [number, number, number] = [Infinity, Infinity, Infinity];
  const max: [number, number, number] = [-Infinity, -Infinity, -Infinity];
  for (let i = 0; i + 2 < points.length; i += 3) {
    const p = into(frame, [points[i]!, points[i + 1]!, points[i + 2]!]);
    for (const k of [0, 1, 2] as const) {
      min[k] = Math.min(min[k], p[k]);
      max[k] = Math.max(max[k], p[k]);
    }
  }
  return min[0] <= max[0] ? { min, max } : null;
}

/** The corners of some parts as they are drawn, in the ship. */
export function pointsOf(d: InteriorDeps, ids: Iterable<number>): number[] {
  const out: number[] = [];
  const at = new THREE.Vector3();
  for (const id of ids) {
    d.ctx.view.scene.object(id)?.traverse((o) => {
      const p = (o as THREE.Mesh).geometry?.getAttribute('position');
      for (let i = 0; p && i < p.count; i++) out.push(...at.fromBufferAttribute(p, i).applyMatrix4(o.matrixWorld).toArray());
    });
  }
  return out;
}

/** The sides of rooms by their records, which are never changed in place. */
const sidesHad = new WeakMap<api.RoomRecord, readonly api.RoomSide[]>();
function sidesOf(c: api.Companion, room: string): readonly api.RoomSide[] {
  const r = c.rooms?.rooms[room];
  if (!r) return [];
  let had = sidesHad.get(r);
  if (!had) sidesHad.set(r, (had = api.roomSides(c, room)));
  return had;
}

export interface Settled {
  /** Where the middle of the base goes, as placeOn takes it. */
  readonly surface: api.ContentsSurface;
  readonly caught: Caught | null;
}

export class Snug {
  private readonly pad: Sketchpad;
  /** What stands round on the surface asked about last. */
  private had: { readonly key: string; readonly design: api.Design; readonly others: readonly { readonly id: number; readonly box: api.Box }[] } | null = null;

  constructor(private readonly d: InteriorDeps) {
    this.pad = new Sketchpad(d, 'neighbors');
  }

  /**
   * `l` moved to where the thing settles. `box`: the thing's own on a surface that faces so, from the place it is put at (its base's middle); null while that isn't known, and
   * nothing is caught. `leave`: the thing's parts.
   */
  settle(l: Landing, box: api.Box | null, leave: readonly number[], on: boolean): Settled {
    const caught = on && box ? this.caught(l, box, leave) : null;
    this.pad.lines((caught?.lines ?? []).map((points) => ({ points, color: INK.shape, dashed: true })));
    return { surface: caught ? { ...l.surface, at: plus(l.surface.at ?? l.at, caught.by) } : l.surface, caught };
  }
  clear(): void {
    this.had = null;
    this.pad.clear();
  }
  dispose(): void {
    this.pad.dispose();
  }

  private caught(l: Landing, box: api.Box, leave: readonly number[]): Caught | null {
    const frame = surfaceFrame(this.d, l);
    const at = into(frame, l.at);
    const move = (p: api.Vec3): api.Vec3 => [p[0] + at[0], p[1] + at[1], p[2] + at[2]];
    const near = this.d.ctx.view.viewport.feetPerPixelAt(l.at) * SNAP_PX;
    return catches({ min: move(box.min), max: move(box.max) }, this.round(l, frame, leave), frame, near);
  }

  private round(l: Landing, frame: api.Mat4, leave: readonly number[]): readonly { readonly id: number; readonly box: api.Box }[] {
    const { design, companion } = this.d.host();
    const key = [l.room, ...frame.map((x) => x.toFixed(3)), ...l.at.map((x) => Math.round(x / (ROUND_FT / 4))), leave.join()].join(' ');
    if (this.had?.key === key && this.had.design === design) return this.had.others;
    const others: { id: number; box: api.Box }[] = [];
    const row = l.room === null ? null : this.d.state.row(l.room);
    const off = new Set([...leave, ...(row?.own ?? []), ...this.d.ctx.view.shown.snapSkip()]);
    const { scene, things } = this.d.ctx.view;
    const seen = new Set<number>();
    for (const [id, b] of scene.boxesOf((row?.contents ?? []).filter((id) => !off.has(id)))) {
      if (seen.has(id) || l.at.some((x, k) => x < b.min[k]! - ROUND_FT || x > b.max[k]! + ROUND_FT)) continue;
      // What is one thing has one box: a prop, a group.
      const all = things.at(id).ids.filter((x) => !off.has(x));
      for (const x of all) seen.add(x);
      const box = boxIn(frame, pointsOf(this.d, all.length ? all : [id]));
      if (box) others.push({ id, box });
    }
    if (l.room !== null && !isFound(l.room)) {
      try {
        for (const s of sidesOf(companion, l.room)) {
          const box = boxIn(frame, s.tris);
          const thin = (k: 0 | 1 | 2): boolean => box !== null && box.max[k] - box.min[k] < STRAIGHT_FT;
          if (box && (thin(0) || thin(1) || thin(2))) others.push({ id: -1, box });
        }
      } catch (err) {
        noAnswer('the walls of a room', err);
      }
    }
    this.had = { key, design, others };
    return others;
  }
}
