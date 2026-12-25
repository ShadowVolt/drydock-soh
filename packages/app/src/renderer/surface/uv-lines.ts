// SPDX-License-Identifier: MIT
// Which lines and dots the UV editor draws, and how strongly (UI follow-up Task 5). Faces of a trim sheet lie stacked by
// the hundred on the same strips, so drawing every face's outline hides the image. Here edges at one place in UV are one
// line; a line is an island edge (the strong ones) or an inner edge, between two triangles of one island that lie on its
// two sides; and inner edges and dots fade out where they crowd on screen.
//
// Prior art: mainstream UV editors draw island outlines over a faint wire and thin the wire when zoomed out. The crowding
// measure is line density: in a small cell, its area over the length of the lines in it is their typical spacing
// (lines lying along one another count once).
// Lengths are in image heights (v as it is, u times the image's aspect), so one scale, px per V, takes them to the
// screen. Bulk data in typed arrays. Pure: no DOM, tested in Node.
import type { UvView } from './uv-pick';

/** Edges and corners this close in UV are one. */
export const SAME_SPOT = 1e-5;
/** Inner edges and dots closer together on screen than this (px) don't show; from CROWD_FULL_PX on they show in full. */
export const CROWD_NONE_PX = 6;
export const CROWD_FULL_PX = 18;
/** This many picked corners (counted by place in UV) always show their dots. */
export const FEW_DOTS = 32;

/** How much of an inner edge or a dot shows at a typical spacing of `px` on screen: 0 to 1, smoothly. */
export function crowdShare(px: number): number {
  const t = Math.max(0, Math.min(1, (px - CROWD_NONE_PX) / (CROWD_FULL_PX - CROWD_NONE_PX)));
  return t * t * (3 - 2 * t);
}

/** The distinct lines and corner spots of the faces shown. */
export interface UvLines {
  /** Each line's ends in UV, four numbers a line. */
  readonly ends: Float32Array;
  /** 1 for a line that ends an island in some copy, 0 for one inside. */
  readonly strong: Uint8Array;
  /** Each line's least triangle height over it, in image heights: an edge of a sliver crowds its neighbors. */
  readonly height: Float32Array;
  /** Face f's outline edge k is faceLine[faceStart[f] + k] (-1: its ends are one spot, or no numbers). */
  readonly faceStart: Int32Array;
  readonly faceLine: Int32Array;
  /** Beside faceLine: 1 where that face's own edge ends its island. */
  readonly edgeStrong: Uint8Array;
  /** Face f's corner c lies at spot cornerSpot[cornerStart[f] + c]. */
  readonly cornerStart: Int32Array;
  readonly cornerSpot: Int32Array;
  /** Each spot's UV, two numbers a spot. */
  readonly spots: Float32Array;
  /** Each face's stack: faces of islands drawn by the same lines share a number. */
  readonly stack: Int32Array;
  /** The image's width over its height, which the lengths were measured at. */
  readonly aspect: number;
}

/** Numbers each corner's place in UV: corners within SAME_SPOT each way share a number. */
function weld(v: UvView, cornerStart: Int32Array): { cornerSpot: Int32Array; spots: Float64Array; n: number } {
  const total = cornerStart[v.faces.length]!;
  const cornerSpot = new Int32Array(total);
  const spots = new Float64Array(total * 2);
  const next = new Int32Array(total);
  const heads = new Map<number, number>();
  // Cells ten times the tolerance: a corner looks past its own cell only beside a border.
  const cell = SAME_SPOT * 10;
  const key = (x: number, y: number): number => x * 0x4000000 + y;
  let n = 0;
  for (let f = 0; f < v.faces.length; f++) {
    const uvs = v.faces[f]!.uvs;
    for (let c = 0; c < uvs.length; c++) {
      const a = uvs[c]![0], b = uvs[c]![1];
      const x0 = Math.floor((a - SAME_SPOT) / cell), x1 = Math.floor((a + SAME_SPOT) / cell), y0 = Math.floor((b - SAME_SPOT) / cell), y1 = Math.floor((b + SAME_SPOT) / cell);
      let at = -1;
      // A UV that is no number, or endless, has no neighbors to look for: a spot of its own, which no line is drawn to.
      const real = Number.isFinite(a) && Number.isFinite(b);
      for (let x = x0; real && x <= x1 && at < 0; x++) for (let y = y0; y <= y1 && at < 0; y++) {
        for (let s = heads.get(key(x, y)) ?? -1; s >= 0; s = next[s]!) {
          if (Math.abs(spots[s * 2]! - a) <= SAME_SPOT && Math.abs(spots[s * 2 + 1]! - b) <= SAME_SPOT) {
            at = s;
            break;
          }
        }
      }
      if (at < 0) {
        at = n++;
        spots[at * 2] = a;
        spots[at * 2 + 1] = b;
        if (real) {
          const k = key(Math.floor(a / cell), Math.floor(b / cell));
          next[at] = heads.get(k) ?? -1;
          heads.set(k, at);
        }
      }
      cornerSpot[cornerStart[f]! + c] = at;
    }
  }
  return { cornerSpot, spots, n };
}

/**
 * The distinct lines of `v`'s faces. `island` gives each face's island (-1 while it isn't known: its part stands in for
 * telling inner edges, and it stacks by itself); `aspect` is the image's width over its height.
 */
export function linesOf(v: UvView, island: Int32Array, aspect: number): UvLines {
  const n = v.faces.length;
  const faceStart = new Int32Array(n + 1), cornerStart = new Int32Array(n + 1);
  for (let f = 0; f < n; f++) {
    faceStart[f + 1] = faceStart[f]! + v.faces[f]!.outline.length;
    cornerStart[f + 1] = cornerStart[f]! + v.faces[f]!.uvs.length;
  }
  const { cornerSpot, spots, n: spotCount } = weld(v, cornerStart);
  const edges = faceStart[n]!;
  const faceLine = new Int32Array(edges).fill(-1);
  const side = new Uint8Array(edges);
  const endsAt = new Int32Array(edges * 2);
  const height = new Float32Array(edges).fill(Infinity);
  const byEnds = new Map<number, number>();
  let count = 0;
  for (let f = 0; f < n; f++) {
    const outline = v.faces[f]!.outline;
    for (let k = 0; k < outline.length; k++) {
      const a = outline[k]![0], b = outline[k]![1], at = cornerStart[f]!;
      // The triangle's third corner: the edge's two are two of its three.
      const t = Math.floor(a / 3) * 3, c = t * 3 + 3 - a - b;
      const pa = cornerSpot[at + a]!, pb = cornerSpot[at + b]!, pc = cornerSpot[at + c]!;
      const lo = Math.min(pa, pb), hi = Math.max(pa, pb);
      const x = spots[lo * 2]!, y = spots[lo * 2 + 1]!, dx = (spots[hi * 2]! - x) * aspect, dy = spots[hi * 2 + 1]! - y;
      if (lo === hi || !Number.isFinite(dx + dy)) continue;
      const key = lo * spotCount + hi;
      let l = byEnds.get(key);
      if (l === undefined) {
        l = count++;
        byEnds.set(key, l);
        endsAt[l * 2] = lo;
        endsAt[l * 2 + 1] = hi;
      }
      const e = faceStart[f]! + k;
      faceLine[e] = l;
      const cross = dx * (spots[pc * 2 + 1]! - y) - dy * (spots[pc * 2]! - x) * aspect;
      side[e] = cross > 0 ? 1 : cross < 0 ? 2 : 0;
      // A triangle with no area has no side and no height to speak of.
      if (cross !== 0) height[l] = Math.min(height[l]!, Math.abs(cross) / Math.hypot(dx, dy));
    }
  }
  // ---- an island's own edge with its triangles on both sides is inner; on one side (its rim, or a fold), strong
  const groups = new Map<string, number>();
  const groupOf = new Int32Array(n);
  let islands = 0;
  for (let f = 0; f < n; f++) islands = Math.max(islands, island[f]! + 1);
  for (let f = 0; f < n; f++) {
    if (island[f]! >= 0) groupOf[f] = island[f]!;
    else {
      const k = `${v.faces[f]!.part}/${v.faces[f]!.state ?? ''}`;
      groupOf[f] = groups.get(k) ?? groups.set(k, islands + groups.size).get(k)!;
    }
  }
  const sides = new Map<number, number>();
  for (let f = 0; f < n; f++) for (let e = faceStart[f]!; e < faceStart[f + 1]!; e++) {
    if (faceLine[e]! < 0) continue;
    const k = groupOf[f]! * count + faceLine[e]!;
    sides.set(k, (sides.get(k) ?? 0) | side[e]!);
  }
  const strong = new Uint8Array(count), edgeStrong = new Uint8Array(edges);
  for (let f = 0; f < n; f++) for (let e = faceStart[f]!; e < faceStart[f + 1]!; e++) {
    if (faceLine[e]! < 0 || sides.get(groupOf[f]! * count + faceLine[e]!) === 3) continue;
    edgeStrong[e] = 1;
    strong[faceLine[e]!] = 1;
  }
  const ends = new Float32Array(count * 4);
  for (let l = 0; l < count; l++) for (let k = 0; k < 2; k++) {
    ends[l * 4 + k * 2] = spots[endsAt[l * 2 + k]! * 2]!;
    ends[l * 4 + k * 2 + 1] = spots[endsAt[l * 2 + k]! * 2 + 1]!;
  }
  return {
    ends, strong, height: height.slice(0, count), faceStart, faceLine, edgeStrong, cornerStart, cornerSpot,
    spots: Float32Array.from(spots.subarray(0, spotCount * 2)), stack: stacksOf(n, island, faceStart, faceLine, edgeStrong), aspect,
  };
}

/** Each face's stack: the islands whose rims are the same lines are copies of one another. */
function stacksOf(n: number, island: Int32Array, faceStart: Int32Array, faceLine: Int32Array, edgeStrong: Uint8Array): Int32Array {
  const members = new Map<number, number[]>();
  for (let f = 0; f < n; f++) {
    const k = island[f]! >= 0 ? island[f]! : -1 - f;
    const m = members.get(k);
    if (m) m.push(f);
    else members.set(k, [f]);
  }
  const ids = new Map<string, number>();
  const stack = new Int32Array(n);
  for (const [k, faces] of members) {
    const rim = new Set<number>();
    for (const f of faces) for (let e = faceStart[f]!; e < faceStart[f + 1]!; e++) if (faceLine[e]! >= 0 && (k < 0 || edgeStrong[e])) rim.add(faceLine[e]!);
    const name = rim.size ? [...rim].sort((a, b) => a - b).join() : `alone ${k}`;
    const id = ids.get(name) ?? ids.set(name, ids.size).get(name)!;
    for (const f of faces) stack[f] = id;
  }
  return stack;
}

/** The cells a side of which crowding is measured over: at least this many px on screen, and less than twice it. */
const CELL_PX = 24;
/** No more cells than this, however far UVs run: the cells grow instead. */
const MAX_CELLS = 1 << 22;
/** Lines this near one direction (a sixteenth of a half turn) and place (cells over this) look like one line. */
const DIRECTIONS = 16;
const ROWS = 24;
/** No more samples along one line than this. */
const MAX_SAMPLES = 512;

/**
 * How closely lines and spots lie together on screen. The measure is taken over cells of 24 to 48 px, fixed to the image
 * (so panning changes nothing), once for each doubling of the zoom.
 */
export class Crowding {
  private readonly lineCache = new Map<number, Float32Array>();
  private readonly box: readonly [number, number, number, number];

  constructor(private readonly l: UvLines) {
    const b: [number, number, number, number] = [Infinity, Infinity, -Infinity, -Infinity];
    for (let i = 0; i + 1 < l.spots.length; i += 2) {
      const x = l.spots[i]! * l.aspect, y = l.spots[i + 1]!;
      if (!Number.isFinite(x + y)) continue;
      b[0] = Math.min(b[0], x);
      b[1] = Math.min(b[1], y);
      b[2] = Math.max(b[2], x);
      b[3] = Math.max(b[3], y);
    }
    this.box = b[0] <= b[2] ? b : [0, 0, 0, 0];
  }

  /** The cells for a zoom of `pxPerV`: their size's power of two, size and number across and up. */
  private cells(pxPerV: number): { k: number; size: number; nx: number; ny: number } {
    const [x0, y0, x1, y1] = this.box;
    for (let k = Math.ceil(Math.log2(CELL_PX / pxPerV)); ; k++) {
      const size = 2 ** k, nx = Math.floor((x1 - x0) / size) + 1, ny = Math.floor((y1 - y0) / size) + 1;
      if (nx * ny <= MAX_CELLS) return { k, size, nx, ny };
    }
  }

  /** Each line's typical spacing from the lines round it, in image heights; times px per V it is px on screen. */
  lines(pxPerV: number): Float32Array {
    const { k, size, nx, ny } = this.cells(pxPerV);
    const had = this.lineCache.get(k);
    if (had) return had;
    const { ends, aspect, height } = this.l;
    const n = height.length;
    const [x0, y0] = this.box;
    const length = new Float32Array(nx * ny);
    const walk = (l: number, at: (cell: number, part: number, row: number) => void): void => {
      // Read from its left end (or its lower, when upright), so a line and its twin the other way fall in the same row.
      const p = ends[l * 4]! * aspect - x0, q = ends[l * 4 + 1]! - y0, r = ends[l * 4 + 2]! * aspect - x0, s = ends[l * 4 + 3]! - y0;
      const back = r < p || (r === p && s < q);
      const ax = back ? r : p, ay = back ? s : q, dx = (back ? p : r) - ax, dy = (back ? q : s) - ay;
      const len = Math.hypot(dx, dy), steps = Math.min(MAX_SAMPLES, Math.max(1, Math.ceil((len / size) * 2)));
      const turn = (((Math.atan2(dy, dx) / Math.PI + 1) * DIRECTIONS + 0.5) | 0) % DIRECTIONS;
      for (let s = 0; s < steps; s++) {
        const t = (s + 0.5) / steps;
        const x = Math.max(0, Math.min(nx - 1, Math.floor((ax + dx * t) / size))), y = Math.max(0, Math.min(ny - 1, Math.floor((ay + dy * t) / size)));
        // Which of the cell's rows it runs along: its distance from the cell's middle, square to it.
        const off = len > 0 ? ((ax - (x + 0.5) * size) * dy - (ay - (y + 0.5) * size) * dx) / len / size : 0;
        at(y * nx + x, len / steps, turn * ROWS * 2 + Math.max(0, Math.min(ROWS * 2 - 1, Math.round(Math.abs(off) * ROWS) + (off < 0 ? ROWS : 0))));
      }
    };
    // Lines along one row of a cell look like one line: the first there stands for them all.
    const first = new Map<number, number>();
    for (let l = 0; l < n; l++) walk(l, (c, part, row) => {
      const k = c * DIRECTIONS * ROWS * 2 + row;
      const had = first.get(k);
      if (had === undefined) first.set(k, l);
      if (had === undefined || had === l) length[c] = length[c]! + part;
    });
    const out = new Float32Array(n);
    for (let l = 0; l < n; l++) {
      let sum = 0, steps = 0;
      walk(l, (c) => {
        sum += length[c]!;
        steps++;
      });
      out[l] = Math.min(height[l]!, (size * size * steps) / sum);
    }
    this.lineCache.set(k, out);
    return out;
  }

  /** Each spot's typical distance from the spots round it that `on` marks, in image heights. */
  spots(pxPerV: number, on: Uint8Array): Float32Array {
    const { size, nx, ny } = this.cells(pxPerV);
    const { spots, aspect } = this.l;
    const [x0, y0] = this.box;
    const count = new Int32Array(nx * ny);
    const cellOf = (s: number): number => Math.min(ny - 1, Math.floor((spots[s * 2 + 1]! - y0) / size)) * nx + Math.min(nx - 1, Math.floor((spots[s * 2]! * aspect - x0) / size));
    for (let s = 0; s < on.length; s++) if (on[s]) count[cellOf(s)] = count[cellOf(s)]! + 1;
    const out = new Float32Array(on.length);
    for (let s = 0; s < on.length; s++) if (on[s]) out[s] = size / Math.sqrt(count[cellOf(s)]!);
    return out;
  }
}
