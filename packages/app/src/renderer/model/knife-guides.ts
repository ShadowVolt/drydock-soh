// SPDX-License-Identifier: MIT
// Where the knife's next point goes, or one that is dragged: a line that is nearly in the direction of an edge of the face, or nearly square to the line before it, goes
// exactly there, and so does one that is nearly level with the first point, so that an outline closes square. What is typed holds: a length, and the angle to the line
// before, or, for the first line, to the longest edge of the face. Numbers in feet and places of the ship; the pointer and what is drawn are knife-tool.ts's.
//
// The sums are the room tool's (interior/side-angles.ts), in the plane of the face that the pointer is on. On a skin that bends they hold as far as it is nearly level.
import * as api from '@drydock-soh/core/api';
import { fitCorner, type Side, type Typed } from '../interior/side-angles';

type V = api.Vec3;
type V2 = api.Vec2;

/** A line within this of a guide goes there, in degrees. */
export const GUIDE_WITHIN = 5;
/** Two places this far off level with each other, for the feet between them, are on one plane for a guide. */
const LEVEL = 0.1;

/** The face that a line goes over: its way out, and its edges by their ends. */
export interface KnifeFace {
  readonly normal: V;
  readonly edges: readonly (readonly [V, V])[];
}
/** A line to the place looked for: the point it comes from, which stays, and the one before that, or null. */
export interface KnifeSide {
  readonly from: V;
  readonly beyond: V | null;
}
/** What is typed at the pointer for the first of the lines, in feet and degrees. */
export interface KnifeTyped {
  readonly length: number | null;
  readonly angle: number | null;
}
export interface Guided {
  readonly at: V;
  /** The thin lines to draw: along each line that a guide or a typed angle holds, and from the first point where it is level with that. */
  readonly guides: readonly (readonly [V, V])[];
}

const minus = (a: V, b: V): V => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const along = (a: V, b: V, k: number): V => [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k];
const dot = (a: V, b: V): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a: V, b: V): V => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const length = (a: V): number => Math.hypot(a[0], a[1], a[2]);
const unit = (a: V): V | null => {
  const l = length(a);
  return l > 1e-9 ? [a[0] / l, a[1] / l, a[2] / l] : null;
};

/** The directions of the face's edges, laid in its plane, the longest edge first. */
function waysOf(face: KnifeFace): V[] {
  return [...face.edges]
    .map(([a, b]) => minus(b, a))
    .sort((a, b) => length(b) - length(a))
    .map((d) => unit(along(d, face.normal, -dot(d, face.normal))))
    .filter((d): d is V => d !== null);
}

/** The length of a line from `side` to `at`, and its angle, from 0 to 180: to the line before it, or to the face's longest edge; null for none. */
export function figuresAt(at: V, side: KnifeSide, face: KnifeFace | null): { readonly ft: number; readonly deg: number | null } {
  const way = minus(at, side.from);
  const base = side.beyond ? unit(minus(side.beyond, side.from)) : ((face && waysOf(face)[0]) ?? null);
  const u = unit(way);
  return { ft: length(way), deg: u && base ? (Math.acos(Math.max(-1, Math.min(1, dot(u, base)))) * 180) / Math.PI : null };
}

/**
 * The place for a pointer that is on the face at `to`, for the lines `sides` that meet there (one while a line is drawn, two for a point between two). `snap`: guides hold;
 * `level`: the first point, to line up with. Null where what is typed and the lines have no place in common.
 */
export function guided(to: V, sides: readonly KnifeSide[], face: KnifeFace, o: { readonly snap: boolean; readonly level?: V | null; readonly typed?: KnifeTyped }): Guided | null {
  const first = sides[0];
  const n = unit(face.normal);
  if (!first || !n) return { at: to, guides: [] };
  const ways = waysOf(face);
  const u = ways[0] ?? unit(cross(n, Math.abs(n[2]) < 0.9 ? [0, 0, 1] : [1, 0, 0]));
  if (!u) return { at: to, guides: [] };
  const v = cross(n, u);
  const flat = (p: V): V2 => {
    const d = minus(p, first.from);
    return [dot(d, u), dot(d, v)];
  };
  const back = (p: V2): V => along(along(first.from, u, p[0]), v, p[1]);
  const heading = (d: V): number => Math.atan2(dot(d, v), dot(d, u));
  const isLevel = (p: V): boolean => Math.abs(dot(minus(p, to), n)) <= LEVEL * length(minus(p, to)) + 0.01;
  const refs = ways.map(heading);
  const flats = sides.map((s): Side => {
    const next = s.beyond && unit(minus(s.beyond, s.from));
    return { at: flat(s.from), next: next ? heading(next) : null, refs, step: 90 };
  });
  const typed: Typed[] = [];
  if (o.typed?.length != null) typed.push({ side: 0, of: 'length', value: Math.abs(o.typed.length) });
  if (o.typed?.angle != null) typed.push({ side: 0, of: 'angle', value: o.typed.angle });
  const snap = o.snap && sides.every((s) => isLevel(s.from));
  if (!snap && !typed.length) return { at: to, guides: [] };
  const p = flat(to);
  // Within so many degrees is so many feet at the end of a line, which is what fitCorner asks; of two lines the shorter says it.
  const near = Math.min(...flats.map((s) => Math.hypot(p[0] - s.at[0], p[1] - s.at[1]))) * Math.sin((GUIDE_WITHIN * Math.PI) / 180) + 1e-9;
  const level = snap && o.level && isLevel(o.level) ? flat(o.level) : undefined;
  const got = fitCorner(p, flats, { near, snap, typed, level });
  if (!got) return null;
  if (!got.held.length && !typed.length) return { at: to, guides: [] };
  const at = back(got.at);
  const guides = got.held.map((i): readonly [V, V] => [sides[i]!.from, along(at, minus(at, sides[i]!.from), 0.5)]);
  if (got.level && o.level) guides.push([o.level, at]);
  return { at, guides };
}

/** Where the line from `from` on through `to` crosses the edge that `on` lies on, as the face's plane has it; null where it doesn't cross it. */
export function crossing(from: V, to: V, on: V, face: KnifeFace): V | null {
  const n = unit(face.normal);
  const way = unit(minus(to, from));
  if (!n || !way) return null;
  // Square to the line, in the plane: how far a place is off it.
  const off = cross(n, way);
  for (const [a, b] of face.edges) {
    const d = minus(b, a);
    const l = length(d);
    const k = l > 0 ? dot(minus(on, a), d) / (l * l) : 0;
    // As near as the part's points are taken for one.
    if (!(l > 0) || length(minus(along(a, d, k), on)) > api.FUZZ) continue;
    const [p, q] = [dot(minus(a, from), off), dot(minus(b, from), off)];
    if (Math.abs(p - q) < 1e-9 * l) return null;
    const t = p / (p - q);
    if (t < 0 || t > 1) return null;
    const at = along(a, d, t);
    return dot(minus(at, from), way) > 0 ? at : null;
  }
  return null;
}
