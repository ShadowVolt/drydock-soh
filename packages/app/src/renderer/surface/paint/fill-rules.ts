// SPDX-License-Identifier: MIT
// What a fill layer's controls decide without a page (fill-form.ts): its kind, which way a gradient runs, and where its two
// ends lie. Core keeps a gradient as two points on the ship in feet, so "toward the bow" is worked out here once, over the
// faces that show the texture, and stays there until the user fits it again.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../../shared/text';
import { grouped } from '../../status-budget';
import { paletteRow } from '../palette-pictures';
import { towardOf, WAYS, type Toward } from './mask-rules';

export type Fill = NonNullable<api.PaintLayer['fill']>;
export type Gradient = Extract<Fill, { kind: unknown }>;
export type FillColor = Exclude<Fill, { kind: unknown }>;
export type FillKind = 'color' | Gradient['kind'];
type Vec3 = readonly [number, number, number];
type State = { readonly design: api.Design; readonly companion: api.Companion };

/** A new fill layer's color: a gray that shows on light and dark alike. */
export const NEW_FILL: FillColor = { rgba: [128, 128, 128, 255] };
/** Ends closer than this, in feet, are one place: a floor has no height for a gradient to run over. */
const FLAT_FT = 0.01;

export const isGradient = (f: Fill): f is Gradient => 'kind' in f;
export const kindOfFill = (f: Fill): FillKind => (isGradient(f) ? f.kind : 'color');

const sub = (a: Vec3, b: Vec3): Vec3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const dot = (a: Vec3, b: Vec3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
/** `a` and `t` times `u` more, to a thousandth of a foot. */
const along = (a: Vec3, u: Vec3, t: number): [number, number, number] => [0, 1, 2].map((k) => Math.round((a[k]! + u[k]! * t) * 1000) / 1000 + 0) as [number, number, number];

/** The direction gradient `g` runs in, of length 1; up for one whose ends are one place. */
function wayOf(g: Gradient): Vec3 {
  const d = sub(g.to, g.from), len = Math.hypot(...d);
  return len > 0 ? [d[0] / len + 0, d[1] / len + 0, d[2] / len + 0] : [0, 0, 1];
}

/** The way a straight gradient runs, by name; 'other' for one that lies along none of the ship's axes. */
export function gradientToward(g: Gradient): Toward {
  const w = wayOf(g);
  return w[2] === 1 ? 'up' : w[2] === -1 ? 'down' : towardOf(w);
}

/** The corners of the faces that show texture `texture`, where they are on the ship. */
export function cornersOf(h: State, texture: string): readonly Vec3[] {
  return api.faceMarks(h.design, api.facesWhere(h.design, h.companion, { texture })).flatMap((f) => f.at);
}

/** The two ends of a gradient over all of `corners`, or null when they have no length that way. */
function endsOver(corners: readonly Vec3[], kind: Gradient['kind'], way: Vec3): Pick<Gradient, 'from' | 'to'> | null {
  if (!corners.length) return null;
  const lo = [Infinity, Infinity, Infinity], hi = [-Infinity, -Infinity, -Infinity];
  for (const q of corners) for (let k = 0; k < 3; k++) (lo[k] = Math.min(lo[k]!, q[k]!)), (hi[k] = Math.max(hi[k]!, q[k]!));
  const mid = [0, 1, 2].map((k) => (lo[k]! + hi[k]!) / 2) as unknown as Vec3;
  let a = Infinity, b = -Infinity, far = 0;
  for (const q of corners) {
    const d = sub(q, mid), t = dot(d, way);
    a = Math.min(a, t);
    b = Math.max(b, t);
    far = Math.max(far, Math.hypot(...d));
  }
  // Round: from the middle out, and the second point says how far.
  if (kind === 'radial') return far < FLAT_FT ? null : { from: along(mid, way, 0), to: along(mid, [1, 0, 0], far) };
  return b - a < FLAT_FT ? null : { from: along(mid, way, a), to: along(mid, way, b) };
}

const vector = (t: Exclude<Toward, 'other'>): Vec3 => (t === 'up' ? [0, 0, 1] : t === 'down' ? [0, 0, -1] : WAYS[t]);

/** Half as light: what a color runs to until the user picks another. */
function darker(c: State['companion'], x: FillColor): FillColor {
  const [r, g, b, a] = 'rgba' in x ? x.rgba : [...(c.surface?.colors?.[x.name] ?? ([128, 128, 128] as const)), 255];
  return { rgba: [r! >> 1, g! >> 1, b! >> 1, a!] };
}

/** Fill `f` as one of `kind`, its colors kept; or why it can't be. A gradient new to the layer runs up, or where the faces are flat, along them. */
export function asKind(h: State, texture: string, f: Fill, kind: FillKind): Fill | string {
  if (kind === 'color') return isGradient(f) ? f.colors[0] : f;
  const colors = isGradient(f) ? f.colors : ([f, darker(h.companion, f)] as const);
  const corners = cornersOf(h, texture);
  for (const t of ['up', 'fore', 'starboard'] as const) {
    const ends = endsOver(corners, kind, vector(t));
    if (ends) return { kind, ...ends, colors };
  }
  return TEXT.surface.layers.fill.noFaces;
}

/** Gradient `g` over all the faces that show the texture as they are now, toward `t` (the way it runs already, when left out); or why not. */
export function fitted(h: State, texture: string, g: Gradient, t?: Exclude<Toward, 'other'>): Fill | string {
  const corners = cornersOf(h, texture);
  if (!corners.length) return TEXT.surface.layers.fill.noFaces;
  const ends = endsOver(corners, g.kind, t ? vector(t) : wayOf(g));
  return ends ? { ...g, ...ends } : TEXT.surface.layers.fill.flat;
}

/** Fill `f` with color `at` (0, or 1 for a gradient's second) set to `to`. */
export function withColor(f: Fill, at: 0 | 1, to: FillColor): Fill {
  if (!isGradient(f)) return to;
  return { ...f, colors: at === 0 ? [to, f.colors[1]] : [f.colors[0], to] };
}

/** The game's memory for a stored picture `w` x `h` at `bits` a pixel: each row fills whole words of 4 bytes, as core counts it (checks/memory.rs). */
const memoryOf = (w: number, h: number, bits: 1 | 8): number => Math.ceil((w * bits) / 32) * 4 * h;

/** What more colors cost texture `texture`, when its sheet is stored in two colors now: it becomes an indexed one, at up to eight times the memory. Null for any other, as an indexed sheet stays one. */
export function growthNote(h: State, texture: string): string | null {
  const t = h.companion.surface?.textures.find((x) => x.id === texture);
  const row = t?.place && paletteRow(h.design, t.place.slot);
  if (t?.depth !== 'auto' || row?.depth !== 1 || !row.size) return null;
  const [w, high] = row.size;
  return TEXT.surface.layers.fill.grows(t.name, grouped(memoryOf(w, high, 1)), grouped(memoryOf(w, high, 8)));
}
