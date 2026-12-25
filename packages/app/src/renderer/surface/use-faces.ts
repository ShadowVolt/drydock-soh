// SPDX-License-Identifier: MIT
// Which faces, edges and strips a place in the core's answer means (api.TrimUse). Pure, so it is tested without a page:
// open-texture.ts asks for what is lit, the pane and the view for what lies under the pointer.
import type * as api from '@drydock-soh/core/api';
import type { Looked } from './open-texture';

/** One number a face of `u`, 1 for those `l` means, in room `room` alone when it isn't null. */
export function litFaces(u: api.TrimUse, l: Looked, room: number | null): Uint8Array {
  const rows = u.faceRows;
  const lit = new Uint8Array(rows.length / 4);
  const place = l.place === null ? null : u.places.findIndex((p) => p.id === l.place);
  const islands = l.islands ? new Set(l.islands) : null;
  // A place that is gone, or a spot with no faces named.
  if (place === null ? !islands : place < 0) return lit;
  for (let f = 0, o = 0; f < lit.length; f++, o += 4) {
    if (place !== null && rows[o] !== place) continue;
    if (islands && !islands.has(rows[o + 1]!)) continue;
    if (room !== null && rows[o + 2] !== room) continue;
    lit[f] = 1;
  }
  return lit;
}

/** The edges to outline, by number: of lit faces, but not between two lit ones in one plane. */
export function litEdges(u: api.TrimUse, lit: Uint8Array): number[] {
  const of = u.edgeOf;
  const out: number[] = [];
  for (let e = 0, o = 0; o < of.length; e++, o += 3) {
    const beside = of[o + 1]!;
    if (lit[of[o]!] && !(beside >= 0 && lit[beside])) out.push(e);
  }
  return out;
}

/** The lit faces, or all of them for null, as an edit or a pick takes them. */
export function selectionOf(u: api.TrimUse, lit: Uint8Array | null): api.UvSelection[] {
  const rows = u.storedRows;
  const by = new Map<string, { part: number; state?: number; faces: number[] }>();
  for (let o = 0; o < rows.length; o += 4) {
    if (lit && !lit[rows[o + 3]!]) continue;
    const part = rows[o]!;
    const state = rows[o + 1]!;
    const key = `${part}/${state}`;
    let s = by.get(key);
    if (!s) by.set(key, (s = state < 0 ? { part, faces: [] } : { part, state, faces: [] }));
    s.faces.push(rows[o + 2]!);
  }
  return [...by.values()];
}

/** Where the edges of each shown face are in `edgeUv`, and the box they fill: worked out once for an answer, as the pointer asks at each move. */
interface Outlines {
  readonly face: Int32Array;
  /** Its first edge, and the one after its last. */
  readonly from: Int32Array;
  readonly to: Int32Array;
  /** Least and most u, least and most v: four numbers a face. */
  readonly box: Float64Array;
}
const outlined = new WeakMap<api.TrimUse, Outlines>();

function outlinesOf(u: api.TrimUse): Outlines {
  const had = outlined.get(u);
  if (had) return had;
  const { edgeOf, edgeUv } = u;
  const n = edgeOf.length / 3;
  // The edges stand in the order of the faces.
  const starts: number[] = [];
  for (let e = 0; e < n; e++) if (!e || edgeOf[e * 3] !== edgeOf[e * 3 - 3]) starts.push(e);
  const out = { face: new Int32Array(starts.length), from: Int32Array.from(starts), to: new Int32Array(starts.length), box: new Float64Array(starts.length * 4) };
  starts.forEach((a, i) => {
    const b = starts[i + 1] ?? n;
    let [u0, u1, v0, v1] = [Infinity, -Infinity, Infinity, -Infinity];
    for (let o = a * 4; o < b * 4; o += 2) {
      const x = edgeUv[o]!;
      const y = edgeUv[o + 1]!;
      if (x < u0) u0 = x;
      if (x > u1) u1 = x;
      if (y < v0) v0 = y;
      if (y > v1) v1 = y;
    }
    out.face[i] = edgeOf[a * 3]!;
    out.to[i] = b;
    out.box.set([u0, u1, v0, v1], i * 4);
  });
  outlined.set(u, out);
  return out;
}

/** Whether (x, y) lies inside the closed outline of edges `a` to `b`: a line to its right crosses it an odd number of times. */
function inside(uv: Float32Array, a: number, b: number, x: number, y: number): boolean {
  let odd = false;
  for (let o = a * 4; o < b * 4; o += 4) {
    const y0 = uv[o + 1]!;
    const y1 = uv[o + 3]!;
    if (y0 > y !== y1 > y && x < uv[o]! + ((y - y0) / (y1 - y0)) * (uv[o + 2]! - uv[o]!)) odd = !odd;
  }
  return odd;
}

/** A face over more whole sheets than this shows every spot of the picture, and isn't looked at sheet by sheet. */
const MOST_SHEETS = 4096;

/** The faces whose own outline holds that spot of the picture, repeats counted in, and only in the state the view shows. */
export function facesAt(u: api.TrimUse, uv: readonly [number, number]): number[] {
  const { face, from, to, box } = outlinesOf(u);
  const out: number[] = [];
  for (let i = 0; i < face.length; i++) {
    const [u0, u1, v0, v1] = [box[i * 4]!, box[i * 4 + 1]!, box[i * 4 + 2]!, box[i * 4 + 3]!];
    // The whole sheets on which the spot is in its box.
    const left = Math.ceil(u0 - uv[0]);
    const right = Math.floor(u1 - uv[0]);
    const low = Math.ceil(v0 - uv[1]);
    const high = Math.floor(v1 - uv[1]);
    let hit = right >= left && high >= low && (right - left + 1) * (high - low + 1) > MOST_SHEETS;
    for (let y = low; y <= high && !hit; y++) for (let x = left; x <= right && !hit; x++) hit = inside(u.edgeUv, from[i]!, to[i]!, uv[0] + x, uv[1] + y);
    if (hit) out.push(face[i]!);
  }
  return out;
}

/** The strip or piece at a px of the picture: the smallest piece that holds it, else the strip. */
export function placeAt(u: api.TrimUse, px: readonly [number, number]): api.PlaceUse | null {
  let piece: api.PlaceUse | null = null;
  let strip: api.PlaceUse | null = null;
  for (const p of u.places) {
    const [x, y, w, h] = p.rect;
    if (px[0] < x || px[0] >= x + w || px[1] < y || px[1] >= y + h) continue;
    if (p.kind !== 'piece') strip ??= p;
    else if (!piece || w * h < piece.rect[2] * piece.rect[3]) piece = p;
  }
  return piece ?? strip;
}

/** The strips as the notes keep them, for the first edit of a found sheet. `names`: other names, by id. */
export function bandsOf(u: api.TrimUse, names?: ReadonlyMap<string, string>): api.TrimBandsInput {
  const named = (p: api.PlaceUse): { id: string; name: string } => ({ id: p.id, name: names?.get(p.id) ?? p.name });
  return {
    size: u.size,
    pxPerFt: u.pxPerFt,
    bands: u.places.filter((p) => p.kind !== 'piece').map((p) => ({ ...named(p), top: p.rect[1], bottom: p.rect[1] + p.rect[3] })),
    boxes: u.places.filter((p) => p.kind === 'piece').map((p) => ({ ...named(p), rect: p.rect })),
  };
}
