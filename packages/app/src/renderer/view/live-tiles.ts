// SPDX-License-Identifier: MIT
// The default tiles of a part while a drag stretches it: they keep their size, as the edit at the end keeps it, so nothing snaps back on
// release. The rule is core's (rust/src/build/tiles_kept.rs); core also says which faces it is for (tiledFaces). It runs here on the drawn
// corners, once a move of the pointer, and asks core nothing.
import type * as api from '@drydock-soh/core/api';

type V3 = [number, number, number];

const dot = (a: V3, b: V3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const sub = (a: V3, b: V3): V3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const cross = (a: V3, b: V3): V3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const unit = (a: V3): V3 | null => {
  const l = Math.hypot(a[0], a[1], a[2]);
  return l > 1e-9 ? [a[0] / l, a[1] / l, a[2] / l] : null;
};
const at3 = (a: ArrayLike<number>, v: number): V3 => [a[3 * v]!, a[3 * v + 1]!, a[3 * v + 2]!];

/** Drawn corners are 32-bit numbers, so a direction is told a little more loosely than core does. */
const SAME_WAY = 1 - 1e-5;
const SAME = 2e-3;

/** How a face's texture lies: uv = uv0 + ((p - p0) . gu, (p - p0) . gv). */
interface Lie {
  readonly n: V3;
  readonly p0: V3;
  readonly uv0: readonly [number, number];
  readonly gu: V3;
  readonly gv: V3;
}

function lieOf(p: ArrayLike<number>, uv: ArrayLike<number>, v: number): Lie | null {
  const [a, b, c] = [at3(p, v), at3(p, v + 1), at3(p, v + 2)];
  const [e1, e2] = [sub(b, a), sub(c, a)];
  const n = unit(cross(e1, e2));
  if (!n) return null;
  const [g11, g12, g22] = [dot(e1, e1), dot(e1, e2), dot(e2, e2)];
  const det = g11 * g22 - g12 * g12;
  const grad = (k: 0 | 1): V3 => {
    const [d1, d2] = [uv[2 * v + 2 + k]! - uv[2 * v + k]!, uv[2 * v + 4 + k]! - uv[2 * v + k]!];
    const [x, y] = [(d1 * g22 - d2 * g12) / det, (d2 * g11 - d1 * g12) / det];
    return [e1[0] * x + e2[0] * y, e1[1] * x + e2[1] * y, e1[2] * x + e2[2] * y];
  };
  return { n, p0: a, uv0: [uv[2 * v]!, uv[2 * v + 1]!], gu: grad(0), gv: grad(1) };
}
const uvAt = (l: Lie, p: V3): [number, number] => {
  const e = sub(p, l.p0);
  return [l.uv0[0] + dot(e, l.gu), l.uv0[1] + dot(e, l.gv)];
};

/** The same texture on a plane that looks along `n`, its up in the direction `up`, with `uv` at `p`. */
function laid(l: Lie, n: V3, up: V3, p: V3, uv: readonly [number, number]): Lie | null {
  const off = dot(up, n);
  const v = unit([up[0] - n[0] * off, up[1] - n[1] * off, up[2] - n[2] * off]);
  if (!v) return null;
  const side = dot(l.gu, cross(l.gv, l.n)) < 0 ? -1 : 1;
  const u = cross(v, n);
  const [ku, kv] = [Math.hypot(...l.gu) * side, Math.hypot(...l.gv)];
  return { n, p0: p, uv0: uv, gu: [u[0] * ku, u[1] * ku, u[2] * ku], gv: [v[0] * kv, v[1] * kv, v[2] * kv] };
}

/** `v` turned the shortest way that brings `a` to `b`; null when they look opposite ways. */
function turned(v: V3, a: V3, b: V3): V3 | null {
  const [w, c] = [cross(a, b), dot(a, b)];
  if (c < -0.999) return null;
  const x = cross(w, v);
  const y = cross(w, x);
  return [v[0] + x[0] + y[0] / (1 + c), v[1] + x[1] + y[1] / (1 + c), v[2] + x[2] + y[2] / (1 + c)];
}

/** Faces of one plane whose texture is one. */
interface Sheet {
  readonly lie: Lie;
  /** Its corners in the texture's own order, its left and lower one first. */
  readonly corners: Int32Array;
}

/** A part's drawn corners at rest, with the faces whose tiles keep their size. */
export class LiveTiles {
  private readonly sheets: Sheet[] = [];
  /** The drawn triangles of those faces, by face, each with its sheet. */
  private readonly faces: { readonly tris: readonly number[]; readonly sheet: Sheet }[] = [];
  private readonly rest: Float32Array;
  private readonly uv: Float32Array;

  constructor(position: Float32Array, uv: Float32Array, drawnToFace: Int32Array, faces: ReadonlySet<number>) {
    this.rest = position.slice();
    this.uv = uv.slice();
    const byFace = new Map<number, number[]>();
    drawnToFace.forEach((f, t) => {
      if (!faces.has(f)) return;
      const l = byFace.get(f);
      if (l) l.push(t);
      else byFace.set(f, [t]);
    });
    const known = new Map<string, { lie: Lie; at: number[] }>();
    const of: { tris: readonly number[]; key: string }[] = [];
    for (const tris of byFace.values()) {
      const lie = tris.map((t) => lieOf(this.rest, this.uv, 3 * t)).find((l) => l !== null);
      if (!lie) continue;
      const zero = uvAt(lie, [0, 0, 0]);
      const r = (x: number, by: number): number => Math.round(x * by) + 0;
      const key = [...lie.n.map((x) => r(x, 1e3)), r(dot(lie.n, lie.p0), 1e2), ...lie.gv.map((x) => r(x, 1e3)), r(zero[0] + 7 * zero[1], 1e2)].join(' ');
      const s = known.get(key) ?? { lie, at: [] };
      known.set(key, s);
      s.at.push(...tris.flatMap((t) => [3 * t, 3 * t + 1, 3 * t + 2]));
      of.push({ tris, key });
    }
    const sheetOf = new Map<string, Sheet>();
    for (const [key, { lie, at }] of known) {
      const order = at.map((v) => {
        const p = at3(this.rest, v);
        const [a, b] = uvAt(lie, p);
        return { v, k: [Math.round((a + b) * 1e3), ...p] };
      });
      order.sort((a, b) => a.k[0]! - b.k[0]! || a.k[1]! - b.k[1]! || a.k[2]! - b.k[2]! || a.k[3]! - b.k[3]!);
      const sheet = { lie, corners: Int32Array.from(order, (o) => o.v) };
      sheetOf.set(key, sheet);
      this.sheets.push(sheet);
    }
    for (const f of of) this.faces.push({ tris: f.tris, sheet: sheetOf.get(f.key)! });
  }

  /** The part's own UVs in `out`. */
  reset(out: Float32Array): void {
    out.set(this.uv);
  }

  /** `out`: the UVs with the part scaled by `m`. As at rest for a move or a turn, and for a mirror, which keeps every corner's. */
  scaled(m: api.Mat4, out: Float32Array): void {
    out.set(this.uv);
    const way = (v: V3): V3 => [m[0]! * v[0] + m[1]! * v[1] + m[2]! * v[2], m[4]! * v[0] + m[5]! * v[1] + m[6]! * v[2], m[8]! * v[0] + m[9]! * v[1] + m[10]! * v[2]];
    const rows: V3[] = [0, 1, 2].map((i) => [m[4 * i]!, m[4 * i + 1]!, m[4 * i + 2]!]);
    const rigid = rows.every((a, i) => rows.every((b, j) => Math.abs(dot(a, b) - (i === j ? 1 : 0)) <= 1e-9));
    if (rigid || dot(cross(rows[0]!, rows[1]!), rows[2]!) <= 0) return;
    const to = new Float32Array(this.rest.length);
    for (const s of this.sheets) {
      for (const v of s.corners) {
        const q = way(at3(this.rest, v));
        to.set([q[0] + m[3]!, q[1] + m[7]!, q[2] + m[11]!], 3 * v);
      }
    }
    this.lay(to, out, () => false, (l) => way(l.gv));
  }

  /** `out`: the UVs with the drawn corners at `to`. */
  moved(to: Float32Array, out: Float32Array): void {
    out.set(this.uv);
    const stayed = (v: number): boolean => this.rest[3 * v] === to[3 * v] && this.rest[3 * v + 1] === to[3 * v + 1] && this.rest[3 * v + 2] === to[3 * v + 2];
    this.lay(to, out, stayed, null);
  }

  /** `up`: where a sheet's up goes when all of the part is scaled; null when points are moved, and each face goes its own way. */
  private lay(to: Float32Array, out: Float32Array, stayed: (v: number) => boolean, up: ((l: Lie) => V3) | null): void {
    const from = new Map(this.sheets.map((s) => [s, s.corners.find(stayed) ?? s.corners[0]!]));
    for (const { tris, sheet } of this.faces) {
      const l = sheet.lie;
      // A face bent by the drag is stored as its triangles, each on its own.
      const seen: { n: V3; tris: number[] }[] = [];
      for (const t of tris) {
        const n = unit(cross(sub(at3(to, 3 * t + 1), at3(to, 3 * t)), sub(at3(to, 3 * t + 2), at3(to, 3 * t))));
        if (!n) continue;
        const g = seen.find((x) => dot(x.n, n) >= SAME_WAY);
        if (g) g.tris.push(t);
        else seen.push({ n, tris: [t] });
      }
      for (const { n, tris: flat } of seen) {
        if (this.rides(to, flat, l)) continue;
        const level = up !== null || dot(l.n, n) >= SAME_WAY;
        let v = from.get(sheet)!;
        if (!level) {
          const own = new Set(flat.flatMap((t) => [3 * t, 3 * t + 1, 3 * t + 2]));
          v = sheet.corners.find((x) => own.has(x) && stayed(x)) ?? sheet.corners.find((x) => own.has(x))!;
        }
        const way = up ? up(l) : turned(l.gv, l.n, n);
        const now = way && laid(l, n, way, at3(to, v), uvAt(l, at3(this.rest, v)));
        if (!now) continue;
        for (const t of flat) for (let k = 3 * t; k < 3 * t + 3; k++) out.set(uvAt(now, at3(to, k)), 2 * k);
      }
    }
  }

  /** Whether triangles have their size still: moved or turned as they were, they take their texture along. */
  private rides(to: Float32Array, tris: readonly number[], l: Lie): boolean {
    const [ku, kv] = [Math.hypot(...l.gu), Math.hypot(...l.gv)];
    let first: Lie | null = null;
    for (const t of tris) {
      const now = lieOf(to, this.uv, 3 * t);
      if (!now) return false;
      if (Math.abs(Math.hypot(...now.gu) / ku - 1) > SAME || Math.abs(Math.hypot(...now.gv) / kv - 1) > SAME || Math.abs(dot(now.gu, now.gv) / (ku * kv)) > SAME) return false;
      first ??= now;
      if (Math.max(...[0, 1, 2].map((k) => Math.max(Math.abs(first!.gu[k]! - now.gu[k]!) / ku, Math.abs(first!.gv[k]! - now.gv[k]!) / kv))) > SAME) return false;
    }
    return true;
  }
}
