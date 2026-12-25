// SPDX-License-Identifier: MIT
// The plan arrangement tests' helpers: seeded cases, the shape rules every result keeps, and the slow reference.
import { expect } from 'vitest';
import type { PlanArrangementResult, PlanCell, PlanOutline } from '../src/index';

// ---- Helpers --------------------------------------------------------------------------------------------------------

/** Seeded noise (mulberry32): the same cases everywhere. */
export function rng(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

export const outline = (id: number, ...xy: number[]): PlanOutline => ({ id, corners: Int32Array.from(xy) });
export const rect = (id: number, x0: number, y0: number, x1: number, y1: number): PlanOutline =>
  outline(id, x0, y0, x1, y0, x1, y1, x0, y1);

/** Twice the signed area of a loop of x, y pairs (exact: the tests keep coordinates small enough for doubles). */
export function area2(l: ArrayLike<number>): number {
  let s = 0;
  const n = l.length / 2;
  for (let i = 0; i < n; i++) {
    const j = (i + 1) % n;
    s += l[2 * i]! * l[2 * j + 1]! - l[2 * j]! * l[2 * i + 1]!;
  }
  return s;
}

export const cellArea2 = (c: PlanCell): number => c.loops.reduce((s, l) => s + area2(l), 0);
export const sign = (v: number): number => (v > 0 ? 1 : v < 0 ? -1 : 0);
/** Twice the signed area of a, b, c; exact (BigInt past the size where doubles stop being exact). */
export function orient(ax: number, ay: number, bx: number, by: number, cx: number, cy: number): number {
  const v = (bx - ax) * (cy - ay) - (by - ay) * (cx - ax);
  if (Math.abs(v) < 2 ** 50) return v;
  const B = BigInt;
  return Math.sign(Number((B(bx) - B(ax)) * (B(cy) - B(ay)) - (B(by) - B(ay)) * (B(cx) - B(ax))));
}

export interface Seg { ax: number; ay: number; bx: number; by: number }

export function edgesOf(l: ArrayLike<number>): Seg[] {
  const n = l.length / 2;
  const out: Seg[] = [];
  for (let i = 0; i < n; i++) {
    const j = (i + 1) % n;
    out.push({ ax: l[2 * i]!, ay: l[2 * i + 1]!, bx: l[2 * j]!, by: l[2 * j + 1]! });
  }
  return out;
}

/** Whether point c lies on segment s, strictly between its ends. */
export function inMiddle(s: Seg, cx: number, cy: number): boolean {
  if (orient(s.ax, s.ay, s.bx, s.by, cx, cy) !== 0) return false;
  if ((cx === s.ax && cy === s.ay) || (cx === s.bx && cy === s.by)) return false;
  return Math.min(s.ax, s.bx) <= cx && cx <= Math.max(s.ax, s.bx) && Math.min(s.ay, s.by) <= cy && cy <= Math.max(s.ay, s.by);
}

export function crossProperly(s: Seg, t: Seg): boolean {
  const d1 = sign(orient(t.ax, t.ay, t.bx, t.by, s.ax, s.ay));
  const d2 = sign(orient(t.ax, t.ay, t.bx, t.by, s.bx, s.by));
  const d3 = sign(orient(s.ax, s.ay, s.bx, s.by, t.ax, t.ay));
  const d4 = sign(orient(s.ax, s.ay, s.bx, s.by, t.bx, t.by));
  return d1 * d2 < 0 && d3 * d4 < 0;
}

/**
 * Whether segment s meets the half-open grid cell [h - 1/2, h + 1/2)^2 (the kernel's rounding cell), exactly: in
 * doubled coordinates, the parameter interval of s inside the cell is not empty.
 */
export function meetsCell(s: Seg, hx: number, hy: number): boolean {
  // Fractions n / d (d > 0), compared by cross-multiplying in BigInt.
  type F = { n: bigint; d: bigint };
  const lt = (a: F, b: F): boolean => a.n * b.d < b.n * a.d;
  const eq = (a: F, b: F): boolean => a.n * b.d === b.n * a.d;
  let lo: F = { n: 0n, d: 1n }, hi: F = { n: 1n, d: 1n };
  let loOpen = false, hiOpen = false;
  for (const [p, q, h] of [[s.ax, s.bx, hx], [s.ay, s.by, hy]] as const) {
    const P = 2n * BigInt(p), D = 2n * (BigInt(q) - BigInt(p)), L = 2n * BigInt(h) - 1n, R = 2n * BigInt(h) + 1n;
    if (D === 0n) {
      if (!(L <= P && P < R)) return false;
      continue;
    }
    // L <= P + tD < R.
    const a: F = D > 0n ? { n: L - P, d: D } : { n: P - R, d: -D };
    const aOpen = D < 0n;
    const b: F = D > 0n ? { n: R - P, d: D } : { n: P - L, d: -D };
    const bOpen = D > 0n;
    if (lt(lo, a)) { lo = a; loOpen = aOpen; } else if (eq(lo, a)) loOpen = loOpen || aOpen;
    if (lt(b, hi)) { hi = b; hiOpen = bOpen; } else if (eq(b, hi)) hiOpen = hiOpen || bOpen;
  }
  return lt(lo, hi) || (eq(lo, hi) && !loOpen && !hiOpen);
}

/** Winding number of a closed loop of x, y pairs around a point not on it. */
export function winding(l: ArrayLike<number>, px: number, py: number): number {
  let w = 0;
  const n = l.length / 2;
  for (let i = 0; i < n; i++) {
    const j = (i + 1) % n;
    const ax = l[2 * i]!, ay = l[2 * i + 1]!, bx = l[2 * j]!, by = l[2 * j + 1]!;
    if (ay <= py) {
      if (by > py && orient(ax, ay, bx, by, px, py) > 0) w++;
    } else if (by <= py && orient(ax, ay, bx, by, px, py) < 0) w--;
  }
  return w;
}

export const inCell = (c: PlanCell, px: number, py: number): boolean => c.loops.reduce((s, l) => s + winding(l, px, py), 0) !== 0;

/** Every rule a result keeps, whatever its input: thrown as a failed expect with the case named. */
export function checkShape(r: PlanArrangementResult, name: string): void {
  // A plain test per rule (an expect per corner is slow over 2,000 cases); the first broken rule fails the test.
  const need = (ok: boolean, what: string): void => {
    if (!ok) expect.fail(what);
  };
  for (const [kind, cells] of [['face', r.faces], ['region', r.regions]] as const) {
    const directed = new Map<string, number>();
    const all: Seg[] = [];
    const corners = new Set<string>();
    for (const [ci, c] of cells.entries()) {
      const where = `${name}: ${kind} ${ci}`;
      need(c.cover.length > 0, `${where} has a cover`);
      for (let i = 1; i < c.cover.length; i++) need(c.cover[i]! > c.cover[i - 1]!, `${where}'s cover is sorted, each once`);
      need(c.loops.length > 0, `${where} has loops`);
      for (const [li, l] of c.loops.entries()) {
        const a = area2(l);
        // The outline counterclockwise first; holes clockwise; none of zero area.
        if (li === 0) need(a > 0, `${where}'s outline is counterclockwise`);
        else need(a < 0, `${where}'s hole ${li} is clockwise`);
        need(l.length / 2 >= 3, `${where}'s loop ${li} has 3 corners or more`);
        const seen = new Set<string>();
        for (let i = 0; i < l.length; i += 2) {
          const k = `${l[i]},${l[i + 1]}`;
          need(!seen.has(k), `${where}'s loop ${li} passes ${k} once`);
          seen.add(k);
          corners.add(k);
        }
        for (const e of edgesOf(l)) {
          const k = `${e.ax},${e.ay}>${e.bx},${e.by}`;
          need(!directed.has(k), `${where}: edge ${k} is used once in its direction`);
          directed.set(k, ci);
          all.push(e);
        }
      }
    }
    // Edges never cross, no corner sits on another edge's middle, and no edge enters the cell of a corner it doesn't
    // end at (the half-step rule: no sliver at a corner). Checked on a bucket grid, as the random cases have many.
    let extent = 0;
    for (const e of all) extent = Math.max(extent, Math.abs(e.ax), Math.abs(e.ay), Math.abs(e.bx), Math.abs(e.by));
    const B = Math.max(64, Math.ceil(extent / 16));
    const buckets = new Map<string, number[]>();
    all.forEach((e, i) => {
      for (let bx = Math.floor((Math.min(e.ax, e.bx) - 1) / B); bx <= Math.floor((Math.max(e.ax, e.bx) + 1) / B); bx++)
        for (let by = Math.floor((Math.min(e.ay, e.by) - 1) / B); by <= Math.floor((Math.max(e.ay, e.by) + 1) / B); by++) {
          const k = `${bx},${by}`;
          (buckets.get(k) ?? buckets.set(k, []).get(k)!).push(i);
        }
    });
    for (const list of buckets.values()) {
      for (let p = 0; p < list.length; p++) {
        for (let q = p + 1; q < list.length; q++) {
          const s = all[list[p]!]!, t = all[list[q]!]!;
          need(!crossProperly(s, t), `${name}: ${kind} edges cross`);
        }
      }
    }
    for (const k of corners) {
      const [cx, cy] = k.split(',').map(Number) as [number, number];
      for (const i of buckets.get(`${Math.floor(cx / B)},${Math.floor(cy / B)}`) ?? []) {
        const e = all[i]!;
        const ends = (e.ax === cx && e.ay === cy) || (e.bx === cx && e.by === cy);
        // A cell lies within sqrt(1/2) of its center: an edge farther than 0.75 can't meet it (a quick test first).
        if (ends || (extent < 2 ** 24 && dist2(cx, cy, e) > 0.5625)) continue;
        need(!inMiddle(e, cx, cy), `${name}: ${kind} corner ${k} on an edge's middle`);
        need(!meetsCell(e, cx, cy), `${name}: ${kind} edge ${e.ax},${e.ay}>${e.bx},${e.by} enters corner ${k}'s cell`);
      }
    }
    // Where an edge's reverse is in the list, the two cells differ in kind (for regions: in cover).
    if (kind === 'region') {
      for (const [k, ci] of directed) {
        const [a, b] = k.split('>');
        const other = directed.get(`${b}>${a}`);
        if (other !== undefined) expect([...cells[other]!.cover], `${name}: regions ${ci} and ${other} share an edge and a cover`).not.toEqual([...cells[ci]!.cover]);
      }
    }
  }
  // Regions are the faces joined: the same total area, exactly.
  const fa = r.faces.reduce((s, c) => s + cellArea2(c), 0);
  const ra = r.regions.reduce((s, c) => s + cellArea2(c), 0);
  expect(ra, `${name}: regions' area equals the faces'`).toBe(fa);
}

/** Every face's edges: as directed half-edges, a cell for each side, for the faces-tile check. */
export function tiles(r: PlanArrangementResult): void {
  const directed = new Set<string>();
  for (const c of r.faces) for (const l of c.loops) for (const e of edgesOf(l)) directed.add(`${e.ax},${e.ay}>${e.bx},${e.by}`);
  // Every region edge is a face edge (regions are made of whole faces).
  for (const c of r.regions) for (const l of c.loops) for (const e of edgesOf(l)) {
    expect(directed.has(`${e.ax},${e.ay}>${e.bx},${e.by}`), 'a region edge is a face edge').toBe(true);
  }
}

/** The exact union area (twice) of axis-aligned rectangles, by compressing coordinates. */
export function rectUnionArea2(rs: readonly PlanOutline[]): number {
  const xs = [...new Set(rs.flatMap((r) => [r.corners[0]!, r.corners[2]!]))].sort((a, b) => a - b);
  const ys = [...new Set(rs.flatMap((r) => [r.corners[1]!, r.corners[5]!]))].sort((a, b) => a - b);
  let s = 0;
  for (let i = 0; i + 1 < xs.length; i++) {
    for (let j = 0; j + 1 < ys.length; j++) {
      const mx = (xs[i]! + xs[i + 1]!) / 2, my = (ys[j]! + ys[j + 1]!) / 2;
      if (rs.some((r) => winding(r.corners, mx, my) !== 0)) s += 2 * (xs[i + 1]! - xs[i]!) * (ys[j + 1]! - ys[j]!);
    }
  }
  return s;
}

/** The ids whose outline winds around the point, sorted, each once (the slow reference). */
export function referenceCover(polys: readonly PlanOutline[], px: number, py: number): number[] {
  return [...new Set(polys.filter((p) => winding(p.corners, px, py) !== 0).map((p) => p.id))].sort((a, b) => a - b);
}

/** Distance from a point to a segment, squared. */
export function dist2(px: number, py: number, s: Seg): number {
  const dx = s.bx - s.ax, dy = s.by - s.ay;
  const len = dx * dx + dy * dy;
  const t = len === 0 ? 0 : Math.max(0, Math.min(1, ((px - s.ax) * dx + (py - s.ay) * dy) / len));
  const x = s.ax + t * dx - px, y = s.ay + t * dy - py;
  return x * x + y * y;
}

// ---- Random cases ---------------------------------------------------------------------------------------------------

export type Kind = 'rects' | 'shared' | 'nested' | 'polys' | 'near' | 'many';

/** A seeded random case: outlines of one kind, with ids drawn from a small set so equal covers happen. */
export function randomCase(seed: number): { kind: Kind; polys: PlanOutline[] } {
  const r = rng(seed);
  const int = (lo: number, hi: number): number => lo + Math.floor(r() * (hi - lo + 1));
  const kinds: Kind[] = ['rects', 'shared', 'nested', 'polys', 'near', 'many'];
  const kind = kinds[seed % kinds.length]!;
  const ids = int(1, 4);
  const id = (): number => int(1, ids);
  const polys: PlanOutline[] = [];
  const flip = (p: PlanOutline): PlanOutline => {
    if (r() < 0.5) return p;
    const c = p.corners, n = c.length / 2, out = new Int32Array(c.length);
    for (let i = 0; i < n; i++) { out[2 * i] = c[2 * (n - 1 - i)]!; out[2 * i + 1] = c[2 * (n - 1 - i) + 1]!; }
    return { id: p.id, corners: out };
  };
  /** A star-shaped polygon (simple) around a center. */
  const star = (cx: number, cy: number, rad: number, n: number): PlanOutline => {
    const xy: number[] = [];
    const angles = Array.from({ length: n }, () => r() * 2 * Math.PI).sort((a, b) => a - b);
    for (const a of angles) {
      const d = rad * (0.3 + 0.7 * r());
      xy.push(Math.round(cx + d * Math.cos(a)), Math.round(cy + d * Math.sin(a)));
    }
    return outline(id(), ...xy);
  };
  switch (kind) {
    case 'rects': {
      // Rectangles on a coarse lattice: shared edges, shared corners, colinear edges, overlaps.
      for (let i = int(2, 8); i > 0; i--) {
        const x = int(0, 10) * 100, y = int(0, 10) * 100;
        polys.push(flip(rect(id(), x, y, x + int(1, 5) * 100, y + int(1, 5) * 100)));
      }
      break;
    }
    case 'shared': {
      // Rooms side by side sharing walls and corners, some touching only at a corner.
      const w = int(2, 4), h = int(1, 3);
      for (let i = 0; i < w; i++) for (let j = 0; j < h; j++) {
        if (r() < 0.75) polys.push(flip(rect(id(), i * 300, j * 200, (i + 1) * 300, (j + 1) * 200)));
      }
      if (polys.length === 0) polys.push(rect(1, 0, 0, 300, 200));
      break;
    }
    case 'nested': {
      // Squares inside squares (holes), sometimes touching the outer's side or corner.
      let x0 = 0, y0 = 0, s = int(8, 12) * 100;
      for (let i = int(2, 4); i > 0 && s >= 200; i--) {
        polys.push(flip(rect(id(), x0, y0, x0 + s, y0 + s)));
        const t = Math.floor(s / 100) - 2;
        const d = int(0, Math.max(0, t)) * 50;
        s = Math.max(100, s - int(2, 4) * 100);
        x0 += r() < 0.3 ? 0 : d;
        y0 += r() < 0.3 ? 0 : d;
      }
      break;
    }
    case 'polys': {
      // Star polygons with corners anywhere: crossings land between grid points and are rounded.
      for (let i = int(2, 6); i > 0; i--) polys.push(star(int(200, 800), int(200, 800), int(100, 500), int(3, 9)));
      break;
    }
    case 'near': {
      // An outline and copies a few grid steps away, some turned a little: near-coincident edges.
      const base = star(500, 500, int(200, 400), int(3, 7));
      polys.push(base);
      for (let i = int(1, 3); i > 0; i--) {
        const dx = int(-3, 3), dy = int(-3, 3);
        const c = Int32Array.from(base.corners, (v, k) => v + (k % 2 === 0 ? dx : dy) + (r() < 0.3 ? int(-2, 2) : 0));
        polys.push(flip({ id: id(), corners: c }));
      }
      if (r() < 0.5) {
        const x = int(300, 600), y = int(300, 600);
        polys.push(rect(id(), x, y, x + int(1, 3), y + int(50, 300)));
      }
      break;
    }
    case 'many': {
      // Many outlines of both sorts.
      for (let i = int(15, 40); i > 0; i--) {
        if (r() < 0.6) {
          const x = int(0, 40) * 25, y = int(0, 40) * 25;
          polys.push(flip(rect(id(), x, y, x + int(1, 8) * 25, y + int(1, 8) * 25)));
        } else polys.push(star(int(0, 1000), int(0, 1000), int(30, 200), int(3, 6)));
      }
      break;
    }
  }
  return { kind, polys };
}

