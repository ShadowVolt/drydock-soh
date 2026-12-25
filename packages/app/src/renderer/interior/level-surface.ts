// SPDX-License-Identifier: MIT
// The level surface the page draws on: a plane through a floor, places on it to places in the ship and back, in (u, v): feet along its
// two axes. No DOM and no worker: a pointer's ray is answered at once. It may lean, as the floor of a tilted room does.
import type * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';

/** A plane: a place on it, its up, and the way its u goes. */
export interface Level {
  readonly at: api.Vec3;
  readonly up: api.Vec3;
  readonly x: api.Vec3;
}
export interface LevelSurface {
  readonly at: api.Vec3;
  /** Its up, of length 1. */
  readonly up: api.Vec3;
  /** The place `over` feet above (u, v), along its up. */
  toShip(uv: api.Vec2, over?: number): api.Vec3;
  /** The nearest place on it, and how far over it `p` is. */
  toLevel(p: api.Vec3): { readonly uv: api.Vec2; readonly over: number };
  /** A room's frame standing there: +z up, x along u. */
  frameAt(uv: api.Vec2): api.Mat4;
  /** Where a ray meets it from its up side, null for nowhere. */
  hit(ray: THREE.Ray): { readonly uv: api.Vec2; readonly at: api.Vec3 } | null;
  /** An outline drawn on it, as corners in a room's frame; what makeRoom takes. The frame stands at the first corner, or is the one given (a second piece of the same room). */
  outline(corners: readonly api.Corner[], frame?: api.Mat4): { readonly frame: api.Mat4; readonly corners: readonly api.Corner[] };
  /** The line of an outline or path drawn on it, along the curve, as places in the ship `over` feet above it. A closed one ends with its first. */
  trace(corners: readonly api.Corner[], closed: boolean, over?: number): api.Vec3[];
}

type V3 = api.Vec3;
type V2 = api.Vec2;

/** A bent line is drawn in stretches of this turn or less. */
const TRACE_TURN = Math.PI / 60;

const add = (a: V3, b: V3): V3 => [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
const sub = (a: V3, b: V3): V3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const mul = (a: V3, k: number): V3 => [a[0] * k, a[1] * k, a[2] * k];
const dot = (a: V3, b: V3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a: V3, b: V3): V3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const unit = (a: V3): V3 => {
  const l = Math.hypot(a[0], a[1], a[2]);
  return l > 0 ? mul(a, 1 / l) : [0, 0, 0];
};
const col = (m: api.Mat4, c: number): V3 => [m[c]!, m[4 + c]!, m[8 + c]!];

// ------------------------------------------------------------------ flat paths of straight and bent stretches

/** One stretch of a flat path: its start, its direction there, its curvature (over 0 turning left), its length and where along the path it starts. */
export interface PathStep {
  readonly p: V2;
  readonly t: V2;
  readonly k: number;
  readonly len: number;
  readonly at: number;
}
const turn2 = (v: V2, a: number): V2 => [v[0] * Math.cos(a) - v[1] * Math.sin(a), v[0] * Math.sin(a) + v[1] * Math.cos(a)];

/** A path's stretches. Two corners in one place leave none. */
export function pathSteps(path: readonly api.Corner[], closed: boolean): PathStep[] {
  const out: PathStep[] = [];
  let at = 0;
  for (let i = 0; i < (closed ? path.length : path.length - 1); i++) {
    const a = path[i]!;
    const b = path[(i + 1) % path.length]!;
    const p = a.at;
    const d: V2 = [b.at[0] - p[0], b.at[1] - p[1]];
    const c = Math.hypot(d[0], d[1]);
    if (!(c > 1e-12)) continue;
    const chord: V2 = [d[0] / c, d[1] / c];
    const angle = 4 * Math.atan(a.bulge ?? 0);
    const straight = Math.abs(angle) < 1e-12;
    const r = straight ? 0 : c / (2 * Math.sin(Math.abs(angle) / 2));
    const l = straight ? c : r * Math.abs(angle);
    out.push({ p, t: straight ? chord : turn2(chord, -angle / 2), k: straight ? 0 : Math.sign(angle) / r, len: l, at });
    at += l;
  }
  return out;
}
export const pathLength = (steps: readonly PathStep[]): number => {
  const last = steps.at(-1);
  return last ? last.at + last.len : 0;
};
function stepAt(st: PathStep, l: number): { p: V2; t: V2 } {
  if (st.k === 0) return { p: [st.p[0] + st.t[0] * l, st.p[1] + st.t[1] * l], t: st.t };
  const m: V2 = [st.p[0] - st.t[1] / st.k, st.p[1] + st.t[0] / st.k];
  const r = turn2([st.p[0] - m[0], st.p[1] - m[1]], st.k * l);
  return { p: [m[0] + r[0], m[1] + r[1]], t: turn2(st.t, st.k * l) };
}
/** The place and direction at `s` feet along a path, held to its ends; a closed one goes round. */
export function pathAt(steps: readonly PathStep[], s: number, closed: boolean): { p: V2; t: V2 } {
  if (!steps.length) return { p: [0, 0], t: [1, 0] };
  const total = pathLength(steps);
  const l = closed ? ((s % total) + total) % total : Math.min(Math.max(s, 0), total);
  let st = steps[0]!;
  for (const x of steps) if (x.at <= l) st = x;
  return stepAt(st, Math.min(l - st.at, st.len));
}

// ------------------------------------------------------------------ the surface

export function levelSurface({ at, up, x }: Level): LevelSurface {
  const z = unit(up);
  const u = unit(sub(x, mul(z, dot(x, z))));
  const v = cross(z, u);
  const toShip = (uv: V2, over = 0): V3 => {
    const p = add(add(at, mul(u, uv[0])), mul(v, uv[1]));
    return over === 0 ? p : add(p, mul(z, over));
  };
  const toLevel = (p: V3): { uv: V2; over: number } => {
    const d = sub(p, at);
    return { uv: [dot(d, u), dot(d, v)], over: dot(d, z) };
  };
  const frameAt = (uv: V2): api.Mat4 => {
    const o = toShip(uv);
    return [u[0], v[0], z[0], o[0], u[1], v[1], z[1], o[1], u[2], v[2], z[2], o[2], 0, 0, 0, 1];
  };
  return {
    at,
    up: z,
    toShip,
    toLevel,
    frameAt,
    hit: (ray) => {
      const o: V3 = [ray.origin.x, ray.origin.y, ray.origin.z];
      const d = unit([ray.direction.x, ray.direction.y, ray.direction.z]);
      const down = -dot(d, z);
      const t = dot(sub(o, at), z) / down;
      if (!(down > 1e-9 && t >= 0)) return null;
      const { uv } = toLevel(add(o, mul(d, t)));
      return { uv, at: toShip(uv) };
    },
    outline: (corners, given) => {
      const frame = given ?? frameAt(corners[0]?.at ?? [0, 0]);
      return {
        frame,
        corners: corners.map((c) => {
          const d = sub(toShip(c.at), col(frame, 3));
          const q: V2 = [dot(d, col(frame, 0)), dot(d, col(frame, 1))];
          return c.bulge ? { at: q, bulge: c.bulge } : { at: q };
        }),
      };
    },
    trace: (corners, closed, over = 0) => {
      const out: V3[] = [];
      for (const st of pathSteps(corners, closed)) {
        const pieces = Math.max(1, Math.ceil(Math.abs(st.k * st.len) / TRACE_TURN));
        for (let i = out.length ? 1 : 0; i <= pieces; i++) out.push(toShip(stepAt(st, (st.len * i) / pieces).p, over));
      }
      return out;
    },
  };
}

/** A level surface at a height in the ship, its axes the ship's own. */
export const levelAt = (z: number): LevelSurface => levelSurface({ at: [0, 0, z], up: [0, 0, 1], x: [1, 0, 0] });
