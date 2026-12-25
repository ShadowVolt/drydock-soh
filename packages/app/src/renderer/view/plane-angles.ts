// SPDX-License-Identifier: MIT
// How a plane stands in the ship, in words and two angles: across it, along it or level, and tilted or turned from there. Both angles are 0 where it stands straight, so
// "straight" can be seen, typed and gone back to. Slice's panel types them, and the two rings of the plane's handles turn them (plane-gizmo.ts). No page needed.
//
//   way      stands                            tilt leans it               turn
//   across   square to the ship's length       fore and aft                to the sides, about the ship's height
//   along    upright, along the ship           to the sides                fore and aft, about the ship's height
//   level    like a floor                      up toward the bow           up toward a side
//
// A plane belongs to the way it is nearest to. While it is turned it keeps the one it had (`wayKept`) until it is well past halfway to another, or its angles would jump
// under the hand.
import type * as api from '@drydock-soh/core/api';

export type PlaneWay = 'across' | 'along' | 'level';
export const PLANE_WAYS: readonly PlaneWay[] = ['across', 'along', 'level'];

/** A plane's two angles, in degrees, from the way it stands; `side` says which way along the axis its arrow points. */
export interface PlaneTurn {
  readonly way: PlaneWay;
  readonly side: 1 | -1;
  readonly tilt: number;
  readonly turn: number;
}

type V = api.Vec3;
/** For each way: the axis its arrow points along, the one it turns toward, and the one it tilts toward. */
const FRAME: Readonly<Record<PlaneWay, { readonly out: V; readonly aside: V; readonly up: V }>> = {
  across: { out: [0, 1, 0], aside: [1, 0, 0], up: [0, 0, 1] },
  along: { out: [1, 0, 0], aside: [0, 1, 0], up: [0, 0, 1] },
  level: { out: [0, 0, 1], aside: [1, 0, 0], up: [0, 1, 0] },
};
/** How far a plane is turned from its way before it belongs to another, as a cosine: 60 degrees. */
const KEEPS = 0.5;
const RAD = Math.PI / 180;

const dot = (a: V, b: V): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a: V, b: V): V => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const mix = (a: V, i: number, b: V, j: number, c: V, k: number): V => [a[0] * i + b[0] * j + c[0] * k, a[1] * i + b[1] * j + c[1] * k, a[2] * i + b[2] * j + c[2] * k];
const unit = (a: V): V => {
  const l = Math.hypot(a[0], a[1], a[2]);
  return l > 0 ? [a[0] / l, a[1] / l, a[2] / l] : [0, 0, 1];
};
/** Float dust taken off, and -0 made 0: a plane set straight is straight to the bit. */
const clean = (a: V): V => {
  const c = (x: number): number => (Math.abs(x) < 1e-12 ? 0 : Math.abs(Math.abs(x) - 1) < 1e-12 ? Math.sign(x) : x);
  return [c(a[0]), c(a[1]), c(a[2])];
};
const degrees = (rad: number): number => Math.round((rad / RAD) * 1e9) / 1e9 + 0;

/** The way a plane is nearest to. */
export function wayOf(normal: V): PlaneWay {
  const n = unit(normal);
  return PLANE_WAYS.reduce((best, w) => (Math.abs(dot(n, FRAME[w].out)) > Math.abs(dot(n, FRAME[best].out)) + 1e-9 ? w : best), 'across' as PlaneWay);
}

/** The way it had, `was`, while the plane is within 60 degrees of it; else the nearest. */
export function wayKept(normal: V, was: PlaneWay | null): PlaneWay {
  return was !== null && Math.abs(dot(unit(normal), FRAME[was].out)) >= KEEPS ? was : wayOf(normal);
}

/** A plane's angles from `way`, the nearest one when left out. */
export function turnOf(normal: V, way: PlaneWay = wayOf(normal)): PlaneTurn {
  const n = unit(normal);
  const f = FRAME[way];
  const side = dot(n, f.out) < 0 ? -1 : 1;
  return { way, side, tilt: degrees(Math.asin(Math.max(-1, Math.min(1, dot(n, f.up))))), turn: degrees(Math.atan2(dot(n, f.aside), dot(n, f.out) * side)) };
}

/** The normal of a plane that stands like `t`. */
export function normalOf(t: PlaneTurn): V {
  const f = FRAME[t.way];
  const [a, b] = [t.tilt * RAD, t.turn * RAD];
  return clean(mix(f.out, t.side * Math.cos(a) * Math.cos(b), f.aside, Math.cos(a) * Math.sin(b), f.up, Math.sin(a)));
}

/** The plane set straight as `way`, its arrow on the side it was. */
export function setStraight(normal: V, way: PlaneWay): V {
  return normalOf({ way, side: dot(normal, FRAME[way].out) < 0 ? -1 : 1, tilt: 0, turn: 0 });
}

/** Whether it stands straight, to a hundredth of a degree. */
export const isStraight = (t: PlaneTurn): boolean => Math.abs(t.tilt) < 0.01 && Math.abs(t.turn) < 0.01;

/** The axes that its two angles turn about, right-handed as they grow: the tilt's lies in the plane, the turn's stays where it is however the plane is tilted. */
export function turnAxes(t: PlaneTurn): { readonly tilt: V; readonly turn: V } {
  const f = FRAME[t.way];
  const b = t.turn * RAD;
  const out: V = [f.out[0] * t.side, f.out[1] * t.side, f.out[2] * t.side];
  const heading = mix(out, Math.cos(b), f.aside, Math.sin(b), f.up, 0);
  // A quarter turn about the axis takes the one onto the other.
  return { tilt: clean(cross(heading, f.up)), turn: clean(cross(out, f.aside)) };
}

/** How near a quarter turn a ring that is dragged goes onto it by itself, in degrees. */
export const STRAIGHT_WITHIN = 2;
const STEP = 15;

/** An angle as a drag gives it: with `steps` (Ctrl) in steps of 15 degrees, else straight when it is nearly so; `fine` (Shift) lets it be. */
export function settledAngle(deg: number, o: { readonly steps: boolean; readonly fine: boolean }): number {
  if (o.steps) return Math.round(deg / STEP) * STEP + 0;
  const straight = Math.round(deg / 90) * 90;
  return !o.fine && Math.abs(deg - straight) <= STRAIGHT_WITHIN ? straight + 0 : deg;
}
