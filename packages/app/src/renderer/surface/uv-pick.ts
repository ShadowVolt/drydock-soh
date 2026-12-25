// SPDX-License-Identifier: MIT
// The UV editor's faces and its picks (Surface B Task 4, design 2026-12-14 §4.1): the faces it shows, each corner's UV
// on the layer shown (Base: the corner UVs; Effects: the effect UVs), and the corners a click, a box or L picks.
//
// The game's Texture Wrapper picks every corner of a shown face whose UV lands within 4 px of the click, square, not
// round (d_SearchTol and SelectVerticesAt, OpenShoresMain@1c4a45c src/lib/designer/core/audesignertexturewrap.cpp:33,
// 718-800), and shows only the picked faces of picked parts (:508-575). The pick here keeps that rule; edges pick their
// two ends, islands every corner of their faces. A grid over the corners' UVs answers a click without walking them all.
//
// Prior art: Blender's UV editor (sticky selection at one UV spot, Select Linked on L); a uniform grid for point picks.
// No DOM: tested in Node.
import * as api from '@drydock-soh/core/api';
import { onLost, type UvUnit } from '@drydock-soh/core-rs';
import { questions } from '../../shared/questions';

/** The game's corner pick: within this many px each way of the pointer (OpenShoresMain@1c4a45c src/lib/designer/core/audesignertexturewrap.cpp:33). */
export const UV_PICK_PX = 4;

/** One face the editor shows: where it lives, its corners' UVs and places (tris order, 3 a triangle) and its outline. */
export interface ShownFace {
  readonly part: number;
  readonly state?: number;
  readonly face: number;
  /** The palette slot it shows, and its surface effect (0 for none). */
  readonly slot: number;
  readonly effect: number;
  readonly uvs: readonly (readonly [number, number])[];
  readonly pos: readonly api.Vec3[];
  /** Its outline: pairs of corner indices, one per edge on the face's edge (a quad's inner diagonal left out). */
  readonly outline: readonly (readonly [number, number])[];
}

/** What the editor shows: the faces, and the selection they came from (each face by index, with its state). */
export interface UvView {
  readonly layer: api.UvLayer;
  readonly faces: readonly ShownFace[];
  readonly sel: readonly api.UvSelection[];
}

/** A corner of the view: face `f` (its index in UvView.faces), corner `c` in tris order. */
export type CornerKey = `${number}:${number}`;
export const cornerKey = (f: number, c: number): CornerKey => `${f}:${c}`;
export const cornerOf = (k: CornerKey): [number, number] => k.split(':').map(Number) as [number, number];

const posKey = (p: api.Vec3): string => `${p[0]},${p[1]},${p[2]}`;

/** The faces made of a mesh last asked for on a layer, by number: an edit leaves most of a design's meshes, and most faces of the one it changes, as they were. */
interface Made {
  mesh: number;
  faces: Map<number, ShownFace>;
  /** The call that last used it. */
  used: number;
}
const made = new Map<string, Made>();
let calls = 0;
/** Meshes no view has asked for in this many calls are forgotten (a drag's preview and the view under it take turns). */
const KEPT_CALLS = 8;
// A core started again numbers its meshes from the start.
onLost(() => made.clear());

/** The answer of uvView in this mesh, face `k`, as ShownFace has it; `had`'s lists where they hold the same numbers. */
function shownFace(u: UvUnit, k: number, had: ShownFace | undefined): ShownFace {
  const c0 = u.starts[k]!, n = u.starts[k + 1]! - c0;
  const e0 = u.outlineStarts[k]!, m = (u.outlineStarts[k + 1]! - e0) / 2;
  let sameUv = had !== undefined && had.uvs.length === n, samePos = sameUv, sameLine = had !== undefined && had.outline.length === m;
  for (let c = 0; sameUv && c < n; c++) sameUv = Object.is(had!.uvs[c]![0], u.uv[(c0 + c) * 2]) && Object.is(had!.uvs[c]![1], u.uv[(c0 + c) * 2 + 1]);
  for (let c = 0; samePos && c < n; c++) for (let j = 0; j < 3; j++) samePos &&= Object.is(had!.pos[c]![j], u.pos[(c0 + c) * 3 + j]);
  for (let e = 0; sameLine && e < m; e++) sameLine = had!.outline[e]![0] === u.outline[e0 + e * 2] && had!.outline[e]![1] === u.outline[e0 + e * 2 + 1];
  const slot = u.slots[k]!, effect = u.effects[k]!;
  if (sameUv && samePos && sameLine && had!.slot === slot && had!.effect === effect) return had!;
  return {
    part: u.part,
    ...(u.state === undefined ? {} : { state: u.state }),
    face: u.faces[k]!,
    slot,
    effect,
    uvs: sameUv ? had!.uvs : Array.from({ length: n }, (_, c): [number, number] => [u.uv[(c0 + c) * 2]!, u.uv[(c0 + c) * 2 + 1]!]),
    pos: samePos ? had!.pos : Array.from({ length: n }, (_, c): api.Vec3 => [u.pos[(c0 + c) * 3]!, u.pos[(c0 + c) * 3 + 1]!, u.pos[(c0 + c) * 3 + 2]!]),
    outline: sameLine ? had!.outline : Array.from({ length: m }, (_, e): [number, number] => [u.outline[e0 + e * 2]!, u.outline[e0 + e * 2 + 1]!]),
  };
}

/**
 * The faces `sel` names, as the editor shows them: a face list as named (its state's mesh for a door, gear, lift or
 * turret), a whole part as the view shows it (a part with states in its shown state, pre-flight ruling R8). On the
 * Effects layer a whole part takes its faces with an effect only (R17). Faces with no triangle are left out. One question
 * a call, for all of it.
 */
export function uvViewOf(d: api.Design, sel: readonly api.UvSelection[], layer: api.UvLayer): UvView {
  const faces: ShownFace[] = [];
  const named: api.UvSelection[] = [];
  const call = ++calls;
  for (const u of questions.uvView({ design: d, companion: api.EMPTY_COMPANION }, sel, layer)) {
    const key = `${layer}|${u.part}|${u.state ?? ''}`;
    const had = made.get(key);
    const same = had?.mesh === u.mesh;
    // The same mesh asked for twice in one call (two entries of a pick), or again: what is made of it stays and grows.
    const now = same || had?.used === call ? had!.faces : new Map<number, ShownFace>();
    u.faces.forEach((f, k) => {
      const before = had?.faces.get(f);
      const sf = same && before ? before : shownFace(u, k, before);
      now.set(f, sf);
      faces.push(sf);
    });
    made.set(key, { mesh: u.mesh, faces: now, used: call });
    named.push({ part: u.part, faces: [...u.faces], ...(u.state === undefined ? {} : { state: u.state }) });
  }
  for (const [key, m] of made) if (call - m.used > KEPT_CALLS) made.delete(key);
  return { layer, faces, sel: named };
}

/** The view's corners as UvCornerRefs for an edit. */
export function cornerRefs(v: UvView, keys: Iterable<CornerKey>): api.UvCornerRef[] {
  const out: api.UvCornerRef[] = [];
  for (const k of keys) {
    const [f, c] = cornerOf(k);
    const sf = v.faces[f];
    if (sf) out.push({ part: sf.part, ...(sf.state === undefined ? {} : { state: sf.state }), face: sf.face, corner: c });
  }
  return out;
}

/** The view's faces whose every corner is in `keys`, as UV selections (one per part and state). */
export function facesPicked(v: UvView, keys: ReadonlySet<CornerKey>): api.UvSelection[] {
  const by = new Map<string, { part: number; state?: number; faces: number[] }>();
  v.faces.forEach((sf, f) => {
    if (!sf.uvs.every((_, c) => keys.has(cornerKey(f, c)))) return;
    const k = `${sf.part}/${sf.state ?? ''}`;
    const e = by.get(k) ?? by.set(k, { part: sf.part, ...(sf.state === undefined ? {} : { state: sf.state }), faces: [] }).get(k)!;
    e.faces.push(sf.face);
  });
  return [...by.values()];
}

/**
 * The faces of the view (their indices, in order) that the faces `sel` names include. Each face is matched only against
 * the selections of its own part, and a long list of face numbers is looked in as a set: a pick of a whole ship is a
 * selection a part, and a ship's faces a long list or two.
 */
export function viewFacesIn(v: UvView, sel: readonly api.UvSelection[]): number[] {
  const byPart = new Map<number, { s: api.UvSelection; set: ReadonlySet<number> | null }[]>();
  for (const s of sel) {
    const list = byPart.get(s.part) ?? byPart.set(s.part, []).get(s.part)!;
    list.push({ s, set: Array.isArray(s.faces) && s.faces.length > 8 ? new Set(s.faces as readonly number[]) : null });
  }
  const out: number[] = [];
  v.faces.forEach((sf, f) => {
    const mine = byPart.get(sf.part);
    if (!mine) return;
    const on = mine.some(({ s, set }) => (s.state === undefined || s.state === 'all' || s.state === sf.state) && (s.faces === undefined || s.faces === 'all' || (set ? set.has(sf.face) : s.faces.includes(sf.face))));
    if (on) out.push(f);
  });
  return out;
}

/** Every corner of the faces `sel` names that the view shows (sync: a 3D pick read into the editor). */
export function cornersOfFaces(v: UvView, sel: readonly api.UvSelection[]): Set<CornerKey> {
  const out = new Set<CornerKey>();
  for (const f of viewFacesIn(v, sel)) v.faces[f]!.uvs.forEach((_, c) => out.add(cornerKey(f, c)));
  return out;
}

/** A grid over the view's corners in UV, so a click finds the corners near it without walking them all. */
export class CornerGrid {
  private readonly cells = new Map<string, CornerKey[]>();
  constructor(readonly v: UvView, private readonly cell = 1 / 64) {
    v.faces.forEach((sf, f) => sf.uvs.forEach((uv, c) => {
      const k = this.cellOf(uv[0], uv[1]);
      (this.cells.get(k) ?? this.cells.set(k, []).get(k)!).push(cornerKey(f, c));
    }));
  }
  private cellOf(u: number, v: number): string {
    return `${Math.floor(u / this.cell)},${Math.floor(v / this.cell)}`;
  }
  /** The corners whose UV lies within `du`, `dv` of (u, v) each way (a square, as the game's pick). */
  near(u: number, v: number, du: number, dv: number): CornerKey[] {
    const out: CornerKey[] = [];
    const [x0, x1, y0, y1] = [Math.floor((u - du) / this.cell), Math.floor((u + du) / this.cell), Math.floor((v - dv) / this.cell), Math.floor((v + dv) / this.cell)];
    // A huge square (zoomed far out) walks every corner instead of every cell.
    if ((x1 - x0 + 1) * (y1 - y0 + 1) > this.cells.size) {
      for (const list of this.cells.values()) for (const k of list) if (this.within(k, u, v, du, dv)) out.push(k);
      return out;
    }
    for (let x = x0; x <= x1; x++) for (let y = y0; y <= y1; y++) for (const k of this.cells.get(`${x},${y}`) ?? []) if (this.within(k, u, v, du, dv)) out.push(k);
    return out;
  }
  private within(k: CornerKey, u: number, v: number, du: number, dv: number): boolean {
    const [f, c] = cornerOf(k);
    const uv = this.v.faces[f]!.uvs[c]!;
    // A hair over, so a corner exactly at the edge of the square (in px, as the game compares) is in it.
    return Math.abs(uv[0] - u) <= du * (1 + 1e-9) + 1e-12 && Math.abs(uv[1] - v) <= dv * (1 + 1e-9) + 1e-12;
  }
}

/** Screen px (x right, y down) to and from UV (v up), as the canvas places the view. */
export interface UvScreen {
  toUv(px: readonly [number, number]): [number, number];
  toPx(uv: readonly [number, number]): [number, number];
  /** UV units per screen px, across and up: a texel shows as a square, so they differ on an image that isn't square. */
  readonly uvPerPx: readonly [number, number];
}

/**
 * Every corner within UV_PICK_PX of `px`, each way (the game's rule): every corner at one UV spot comes together. The
 * game compares whole pixels (QPointF.toPoint, OpenShoresMain@1c4a45c src/lib/designer/core/audesignertexturewrap.cpp:774-781);
 * this compares in floats, under a pixel apart at the square's edge.
 */
export function cornersAt(grid: CornerGrid, s: UvScreen, px: readonly [number, number]): CornerKey[] {
  const [u, v] = s.toUv(px);
  return grid.near(u, v, UV_PICK_PX * s.uvPerPx[0], UV_PICK_PX * s.uvPerPx[1]);
}

/** The squared distance from p to segment a-b. */
function segDist2(p: readonly [number, number], a: readonly [number, number], b: readonly [number, number]): number {
  const [dx, dy] = [b[0] - a[0], b[1] - a[1]];
  const len = dx * dx + dy * dy;
  const t = len > 0 ? Math.max(0, Math.min(1, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len)) : 0;
  const [x, y] = [a[0] + t * dx - p[0], a[1] + t * dy - p[1]];
  return x * x + y * y;
}

/** An outline edge within reach of a click: the view face it belongs to, and the corners a pick of it takes. */
export interface EdgeHit {
  readonly face: number;
  readonly keys: CornerKey[];
}

/**
 * Each face's outline edge nearest `px` within UV_PICK_PX, as its two ends and every corner at their two spots in that
 * face (a quad's ends sit in two triangles), the nearest first. Faces stacked on one another have the same edge at the
 * same distance: the one drawn on top comes first of them, so the order never changes between two clicks. [] when none
 * is that close.
 */
export function edgesAt(v: UvView, s: UvScreen, px: readonly [number, number]): EdgeHit[] {
  const hits: { f: number; a: number; b: number; d: number }[] = [];
  v.faces.forEach((sf, f) => {
    let best: { f: number; a: number; b: number; d: number } | null = null;
    for (const [a, b] of sf.outline) {
      const d = segDist2(px, s.toPx(sf.uvs[a]!), s.toPx(sf.uvs[b]!));
      if (d <= UV_PICK_PX * UV_PICK_PX && (!best || d < best.d)) best = { f, a, b, d };
    }
    if (best) hits.push(best);
  });
  hits.sort((x, y) => Math.round(x.d * 1e4) - Math.round(y.d * 1e4) || y.f - x.f);
  return hits.map(({ f, a, b }) => {
    const sf = v.faces[f]!;
    // Sticky, as Corners mode and Blender's Shared Location: every shown corner at either end's place and UV spot, the
    // neighbor faces' too, so moving the edge never tears its island (review I3).
    const ends = [a, b].map((c) => ({ pos: posKey(sf.pos[c]!), uv: sf.uvs[c]! }));
    const keys: CornerKey[] = [];
    v.faces.forEach((g, gf) => {
      if (g.part !== sf.part || g.state !== sf.state) return;
      g.pos.forEach((p, c) => {
        const uv = g.uvs[c]!;
        if (ends.some((e) => e.pos === posKey(p) && Math.abs(e.uv[0] - uv[0]) <= 1e-6 && Math.abs(e.uv[1] - uv[1]) <= 1e-6)) keys.push(cornerKey(gf, c));
      });
    });
    return { face: f, keys };
  });
}

/** The corners of the outline edge nearest `px` within UV_PICK_PX (edgesAt's first); [] when none is that close. */
export function edgeAt(v: UvView, s: UvScreen, px: readonly [number, number]): CornerKey[] {
  return edgesAt(v, s, px)[0]?.keys ?? [];
}

/** Whether UV point p lies in triangle a b c (either winding). */
function inTri(p: readonly [number, number], a: readonly [number, number], b: readonly [number, number], c: readonly [number, number]): boolean {
  const s = (x: readonly [number, number], y: readonly [number, number], z: readonly [number, number]): number => (y[0] - x[0]) * (z[1] - x[1]) - (y[1] - x[1]) * (z[0] - x[0]);
  const [d1, d2, d3] = [s(a, b, p), s(b, c, p), s(c, a, p)];
  // A triangle with no area (a face mapped to one texel) has no side to be on: p must lie within its bounds.
  if (d1 === 0 && d2 === 0 && d3 === 0) return [0, 1].every((k) => p[k]! >= Math.min(a[k]!, b[k]!, c[k]!) && p[k]! <= Math.max(a[k]!, b[k]!, c[k]!));
  return !((d1 < 0 || d2 < 0 || d3 < 0) && (d1 > 0 || d2 > 0 || d3 > 0));
}

/** The view faces with a UV triangle holding `uv`, in the view's order: the faces stacked there. */
export function facesUnder(v: UvView, uv: readonly [number, number]): number[] {
  const out: number[] = [];
  v.faces.forEach((sf, f) => {
    for (let t = 0; t + 2 < sf.uvs.length; t += 3) if (inTri(uv, sf.uvs[t]!, sf.uvs[t + 1]!, sf.uvs[t + 2]!)) return void out.push(f);
  });
  return out;
}

/** The view face under `px`: one whose UV triangle holds the point, else the face of the nearest corner in reach; null for none. */
export function faceAt(v: UvView, grid: CornerGrid, s: UvScreen, px: readonly [number, number]): number | null {
  const uv = s.toUv(px);
  for (let f = v.faces.length - 1; f >= 0; f--) {
    const sf = v.faces[f]!;
    for (let t = 0; t + 2 < sf.uvs.length; t += 3) if (inTri(uv, sf.uvs[t]!, sf.uvs[t + 1]!, sf.uvs[t + 2]!)) return f;
  }
  const k = cornersAt(grid, s, px)[0];
  return k ? cornerOf(k)[0] : null;
}

/** Each view face's island, as its index in `islands`; -1 for a face none of them holds. */
export function islandIndex(v: UvView, islands: readonly api.Island[]): Int32Array {
  const at = new Map<string, number>();
  islands.forEach((isl, i) => isl.faces.forEach((f) => at.set(`${isl.part}/${isl.state ?? ''}/${f}`, i)));
  return Int32Array.from(v.faces, (sf) => at.get(`${sf.part}/${sf.state ?? ''}/${sf.face}`) ?? -1);
}

/** The island holding view face `f` (an Island of the uvIslands answer), or null. */
export function islandOf(v: UvView, islands: readonly api.Island[], f: number): api.Island | null {
  const sf = v.faces[f];
  if (!sf) return null;
  return islands.find((i) => i.part === sf.part && i.state === sf.state && i.faces.includes(sf.face)) ?? null;
}

/** Every corner of island `isl` the view shows. */
export function islandCorners(v: UvView, isl: api.Island): CornerKey[] {
  const out: CornerKey[] = [];
  v.faces.forEach((sf, f) => {
    if (sf.part === isl.part && sf.state === isl.state && isl.faces.includes(sf.face)) sf.uvs.forEach((_, c) => out.push(cornerKey(f, c)));
  });
  return out;
}

/** The island under `px` and its corners (L, a double click, or a click in Islands mode); [] for none. */
export function islandAt(v: UvView, grid: CornerGrid, islands: readonly api.Island[], s: UvScreen, px: readonly [number, number]): CornerKey[] {
  const f = faceAt(v, grid, s, px);
  if (f === null) return [];
  const isl = islandOf(v, islands, f);
  if (isl) return islandCorners(v, isl);
  // Before the islands arrive: the face alone.
  return v.faces[f]!.uvs.map((_, c) => cornerKey(f, c));
}

/** The corners inside screen box [x0, y0, x1, y1] (either corner first). */
export function cornersInBox(v: UvView, s: UvScreen, box: readonly [number, number, number, number]): CornerKey[] {
  const [x0, x1] = [Math.min(box[0], box[2]), Math.max(box[0], box[2])];
  const [y0, y1] = [Math.min(box[1], box[3]), Math.max(box[1], box[3])];
  const out: CornerKey[] = [];
  v.faces.forEach((sf, f) => sf.uvs.forEach((uv, c) => {
    const [x, y] = s.toPx(uv);
    if (x >= x0 && x <= x1 && y >= y0 && y <= y1) out.push(cornerKey(f, c));
  }));
  return out;
}

/** `picked` changed by `keys` as a click or box does: replace, add (Shift: a click toggles), or take away (Ctrl). */
export function pickWith(picked: ReadonlySet<CornerKey>, keys: readonly CornerKey[], how: 'replace' | 'add' | 'toggle' | 'remove'): Set<CornerKey> {
  if (how === 'replace') return new Set(keys);
  const out = new Set(picked);
  if (how === 'remove') for (const k of keys) out.delete(k);
  else if (how === 'add' || !keys.every((k) => out.has(k))) for (const k of keys) out.add(k);
  else for (const k of keys) out.delete(k);
  return out;
}

/** The UV pins of the view's layer that hold corner `k` (its place and UV, as core's pinHolds reads them). */
export function pinnedCorners(v: UvView, pins: readonly api.UvPin[]): Set<CornerKey> {
  const out = new Set<CornerKey>();
  const mine = pins.filter((p) => p.layer === v.layer);
  if (!mine.length) return out;
  v.faces.forEach((sf, f) => sf.uvs.forEach((uv, c) => {
    const p = sf.pos[c]!;
    if (mine.some((q) => q.part === sf.part && q.state === sf.state && Math.abs(q.at[0] - p[0]) <= 1e-4 && Math.abs(q.at[1] - p[1]) <= 1e-4 && Math.abs(q.at[2] - p[2]) <= 1e-4 && Math.abs(q.uv[0] - uv[0]) <= 1e-6 && Math.abs(q.uv[1] - uv[1]) <= 1e-6)) out.add(cornerKey(f, c));
  }));
  return out;
}
