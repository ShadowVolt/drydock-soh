// SPDX-License-Identifier: MIT
// The gate ship "Marram Light", phase 3: the finish laid over the built ship (ship.ts). Plating on the wrapped hull
// parts, deck, wall and ceiling textures in the rooms, the doors' faces in every state, screens on plates cut to their
// outline, markings, and the palette planned in one pass. Every colour and size here is this design's own choice.
// Each step is tried on its own and logged, so one refusal doesn't lose the rest.
import {
  addPartOfType, addScreenPlate, applyEdits, replaceGeometry, scaleShip, autoUV, facesOf, generateTexture, markingLayer, partTypeName, planPalette, render, renderScreen,
  setFaceAttributes, setPaletteSlot, slotReport, uvReport,
  type Design, type Edit, type Face, type Vec3,
} from '@drydock-soh/core/api';
import { Shell } from './hull';
import { buildShip, CEILING, COLOURS, DECK, PAD, ROOMS, SCALE, sizeSystems, type Built } from './ship';

/** How far past its rectangle a decal's own triangles reach, in feet (the core's texture/decal). */
const MARK_MARGIN_FT = 0.1;

type Colour = readonly [number, number, number];
/** Paint lies over a face's texture by its alpha (render/index.ts: 'its paint over it'): 1 hides the texture, a part of 1 tints it. */
const paint = (c: Colour, cover = 1): { spec: number; a: number; r: number; g: number; b: number; pad: number } =>
  ({ spec: 1, a: Math.round(cover * 65535), r: Math.round(c[0] * 65535), g: Math.round(c[1] * 65535), b: Math.round(c[2] * 65535), pad: 0 });
const pts = (f: Face): Vec3[] => f.tris.flat().map((v) => v.pos);
const normal = (f: Face): Vec3 => {
  const t = f.tris[0]; if (!t) return [0, 0, 1];
  const a = t[0]!.pos, b = t[1]!.pos, c = t[2]!.pos;
  const u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]], v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
  const n: Vec3 = [u[1]! * v[2]! - u[2]! * v[1]!, u[2]! * v[0]! - u[0]! * v[2]!, u[0]! * v[1]! - u[1]! * v[0]!];
  const l = Math.hypot(n[0], n[1], n[2]) || 1;
  return [n[0] / l, n[1] / l, n[2] / l];
};
const middle = (f: Face): Vec3 => { const p = pts(f); return [0, 1, 2].map((i) => p.reduce((s, q) => s + q[i]!, 0) / p.length) as unknown as Vec3; };
const sub = (a: Vec3, b: Vec3): Vec3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const dot = (a: Vec3, b: Vec3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a: Vec3, b: Vec3): Vec3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const unit = (a: Vec3): Vec3 => { const l = Math.hypot(a[0], a[1], a[2]) || 1; return [a[0] / l, a[1] / l, a[2] / l]; };
const triArea = (t: Face['tris'][number]): number => { const n = cross(sub(t[1]!.pos as Vec3, t[0]!.pos as Vec3), sub(t[2]!.pos as Vec3, t[0]!.pos as Vec3)); return Math.hypot(n[0], n[1], n[2]) / 2; };

// ------------------------------------------------------------------ textures anchored to the ship
// The game draws a face's texture at the UVs stored at its corners, with nothing projected at draw time (
// OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.v.glsl:23, 78). autoUV's charts are laid out face group by face group, each from
// its own origin, so two pieces of one wall that don't share an edge (a wall cut round a door) start their panels at
// different places, and a texture drawn to a wall's height (the wall panels, 8 ft high) starts wherever its chart
// does. These set the UVs from where each corner is in the ship instead, so every piece of a surface agrees. Each
// keeps the texture at its own scale on the face: none maps a face onto a plane it leans away from.

/** A face's corners given UVs from a function of their positions (`at` picks it per face; null keeps the face's own). */
type UvAt = (f: Face, i: number) => ((p: Vec3) => readonly [number, number]) | null;
const withUV = (faces: readonly Face[], pick: readonly number[], at: UvAt): Face[] => {
  const on = new Set(pick);
  return faces.map((f, i) => {
    if (!on.has(i)) return f;
    const fn = at(f, i);
    return fn ? { ...f, tris: f.tris.map((t) => t.map((v) => ({ ...v, uv: fn(v.pos as Vec3) as [number, number] }))) } as unknown as Face : f;
  });
};

/**
 * A room's walls laid round it: u runs along the outline of its floor, foot by foot (one repeat each `tileW`), and on
 * round each corner, so the panels run on from wall to wall; v rises from the deck (one repeat each `wallH`), so every
 * wall's panels stand on the deck. A face takes the outline edge it runs along (the one parallel to it, nearest).
 * The outline is followed from its corner furthest aft and to port; it closes back there, where the one break is.
 */
function wallsRound(floor: readonly Face[], tileW: number, wallH: number): UvAt {
  const key = (p: Vec3): string => `${p[0].toFixed(4)},${p[1].toFixed(4)}`;
  const count = new Map<string, { a: Vec3; b: Vec3; n: number }>();
  for (const f of floor) for (const t of f.tris) for (let k = 0; k < 3; k++) {
    const a = t[k]!.pos as Vec3, b = t[(k + 1) % 3]!.pos as Vec3, ka = key(a), kb = key(b), ek = ka < kb ? `${ka}|${kb}` : `${kb}|${ka}`;
    const c = count.get(ek); if (c) c.n++; else count.set(ek, { a, b, n: 1 });
  }
  const rim = [...count.values()].filter((c) => c.n === 1);
  if (rim.length < 3) return () => null;
  // Round the outline, anticlockwise seen from above, from the corner furthest aft and to port.
  const next = new Map<string, Vec3>();
  for (const e of rim) { next.set(key(e.a), e.b); next.set(`r${key(e.b)}`, e.a); }
  const start = rim.map((e) => e.a).reduce((p, q) => (q[1] < p[1] - 1e-6 || (Math.abs(q[1] - p[1]) < 1e-6 && q[0] < p[0]) ? q : p));
  const loop: Vec3[] = [start];
  for (let guard = 0; guard < rim.length; guard++) {
    const cur = loop[loop.length - 1]!, prev = loop[loop.length - 2];
    const cands = rim.flatMap((e) => (key(e.a) === key(cur) ? [e.b] : key(e.b) === key(cur) ? [e.a] : [])).filter((p) => !prev || key(p) !== key(prev));
    const nx = cands[0];
    if (!nx || key(nx) === key(start)) break;
    loop.push(nx);
  }
  const area = loop.reduce((s, p, i) => { const q = loop[(i + 1) % loop.length]!; return s + p[0] * q[1] - q[0] * p[1]; }, 0);
  if (area < 0) loop.reverse(), loop.unshift(loop.pop()!);
  // Drop corners on a straight run, so each wall is one edge.
  const pts2 = loop.filter((p, i) => {
    const a = loop[(i + loop.length - 1) % loop.length]!, b = loop[(i + 1) % loop.length]!;
    return Math.abs((p[0] - a[0]) * (b[1] - p[1]) - (p[1] - a[1]) * (b[0] - p[0])) > 1e-6;
  });
  const edges: { a: Vec3; d: [number, number]; len: number; s0: number }[] = [];
  let s = 0;
  for (let i = 0; i < pts2.length; i++) {
    const a = pts2[i]!, b = pts2[(i + 1) % pts2.length]!, len = Math.hypot(b[0] - a[0], b[1] - a[1]);
    edges.push({ a, d: [(b[0] - a[0]) / len, (b[1] - a[1]) / len], len, s0: s });
    s += len;
  }
  return (f) => {
    const n = normal(f), h = Math.hypot(n[0], n[1]);
    if (h < 0.5) return null;
    const along: [number, number] = [-n[1] / h, n[0] / h], c = middle(f);
    let best: (typeof edges)[number] | null = null, bestD = Infinity;
    for (const e of edges) {
      if (Math.abs(e.d[0] * along[0] + e.d[1] * along[1]) < 0.98) continue;
      const t = (c[0] - e.a[0]) * e.d[0] + (c[1] - e.a[1]) * e.d[1];
      if (t < -1 || t > e.len + 1) continue;
      const dist = Math.abs((c[0] - e.a[0]) * e.d[1] - (c[1] - e.a[1]) * e.d[0]);
      if (dist < bestD) { bestD = dist; best = e; }
    }
    if (!best || bestD > 4) return null;
    const e = best;
    return (p) => [(e.s0 + (p[0] - e.a[0]) * e.d[0] + (p[1] - e.a[1]) * e.d[1]) / tileW, WALL_V * (p[2] - DECK) / wallH];
  };
}
/** Which way v runs up a wall in the image as laid by the generators (checked on renders: the wall panels' kick plate at the deck). */
const WALL_V = 1;
/** Seen from above: u along x, v along y, one repeat each `tile` feet. Every face so mapped agrees with its neighbours. */
const plan = (tile: number): UvAt => () => (p) => [p[0] / tile, p[1] / tile];
// ---- each face by how it truly lies
// Mapping a face from above, or onto the axis plane it is most square to, draws the texture out by 1 / cos of the
// angle between the face and that plane: 4.7 times on a wall raked 12 degrees off upright mapped from above, 1.41 on a
// console face at 45 degrees. So the faces are first gathered into the planes they lie in, and each plane is mapped
// flat on itself (no stretch), from where it is in the ship.

/** Faces lying in one plane: their indices, the plane's outward normal (as the faces are wound) and a point on it. */
interface Flat { faces: number[]; n: Vec3; o: Vec3 }
/** A stretch of edge two planes share: its ends, and the two planes' indices. */
interface Fold { a: number; b: number; p: Vec3; q: Vec3; len: number }
/** Two faces within this of each other's direction are taken as one plane where they touch or lie level: the cosine of 1 degree (the seam check's "flat"). */
const FLAT_COS = Math.cos(Math.PI / 180);
/** How far a corner may stand off a plane and be counted in it, in feet (a choice). */
const FLAT_OFF_FT = 0.01;

/**
 * The picked faces gathered into planes, and the stretches of edge the planes share. Two faces are in one plane when
 * they point the same way (within a degree) and either share a stretch of edge or have every corner in the other's
 * plane (pieces of one surface that don't touch, as a wall cut round an opening). Edges are matched along their lines,
 * so an edge split on one side only (a T-junction) still counts over the stretch the two share.
 */
function flats(faces: readonly Face[], pick: readonly number[]): { planes: Flat[]; of: Map<number, number>; folds: Fold[] } {
  const info = pick.map((i) => {
    const f = faces[i]!;
    let n: Vec3 = [0, 0, 0];
    for (const t of f.tris) { const c = cross(sub(t[1]!.pos as Vec3, t[0]!.pos as Vec3), sub(t[2]!.pos as Vec3, t[0]!.pos as Vec3)); n = [n[0] + c[0], n[1] + c[1], n[2] + c[2]]; }
    const area = Math.hypot(n[0], n[1], n[2]) / 2;
    // The face's outline: its triangles' edges that no other of its triangles has.
    const key = (p: Vec3): string => p.map((x) => Math.round(x * 1e4)).join(',');
    const count = new Map<string, { a: Vec3; b: Vec3; n: number }>();
    for (const t of f.tris) for (let k = 0; k < 3; k++) {
      const a = t[k]!.pos as Vec3, b = t[(k + 1) % 3]!.pos as Vec3, ka = key(a), kb = key(b), ek = ka < kb ? `${ka}|${kb}` : `${kb}|${ka}`;
      const c = count.get(ek); if (c) c.n++; else count.set(ek, { a, b, n: 1 });
    }
    return { i, n: unit(n), area, p: pts(f), edges: [...count.values()].filter((c) => c.n === 1) };
  }).filter((x) => x.area > 1e-9);
  // The stretches of edge each two faces share.
  const touch: Fold[] = [];
  for (let a = 0; a < info.length; a++) for (let b = a + 1; b < info.length; b++) {
    for (const e of info[a]!.edges) {
      const d = sub(e.b, e.a), l = Math.hypot(d[0], d[1], d[2]);
      if (l < 1e-6) continue;
      const u: Vec3 = [d[0] / l, d[1] / l, d[2] / l];
      const off = (p: Vec3): number => { const r = sub(p, e.a), t = dot(r, u); return Math.hypot(r[0] - u[0] * t, r[1] - u[1] * t, r[2] - u[2] * t); };
      for (const g of info[b]!.edges) {
        if (off(g.a) > 1e-3 || off(g.b) > 1e-3) continue;
        const t0 = dot(sub(g.a, e.a), u), t1 = dot(sub(g.b, e.a), u);
        const lo = Math.max(0, Math.min(t0, t1)), hi = Math.min(l, Math.max(t0, t1));
        if (hi - lo < 1e-3) continue;
        touch.push({ a, b, p: [e.a[0] + u[0] * lo, e.a[1] + u[1] * lo, e.a[2] + u[2] * lo], q: [e.a[0] + u[0] * hi, e.a[1] + u[1] * hi, e.a[2] + u[2] * hi], len: hi - lo });
      }
    }
  }
  const root = info.map((_, k) => k);
  const find = (k: number): number => { while (root[k] !== k) k = root[k] = root[root[k]!]!; return k; };
  for (const t of touch) if (dot(info[t.a]!.n, info[t.b]!.n) > FLAT_COS) root[find(t.a)] = find(t.b);
  for (let a = 0; a < info.length; a++) for (let b = a + 1; b < info.length; b++) {
    const A = info[a]!, B = info[b]!;
    if (find(a) === find(b) || dot(A.n, B.n) <= FLAT_COS) continue;
    if (B.p.every((p) => Math.abs(dot(sub(p, A.p[0]!), A.n)) < FLAT_OFF_FT) && A.p.every((p) => Math.abs(dot(sub(p, B.p[0]!), B.n)) < FLAT_OFF_FT)) root[find(a)] = find(b);
  }
  const index = new Map<number, number>(), planes: Flat[] = [], of = new Map<number, number>(), sum: Vec3[] = [], most: number[] = [];
  info.forEach((x, k) => {
    const r = find(k);
    let g = index.get(r);
    if (g === undefined) { g = planes.length; index.set(r, g); planes.push({ faces: [], n: [0, 0, 1], o: x.p[0]! }); sum.push([0, 0, 0]); most.push(0); }
    planes[g]!.faces.push(x.i); of.set(x.i, g);
    sum[g] = [sum[g]![0] + x.n[0] * x.area, sum[g]![1] + x.n[1] * x.area, sum[g]![2] + x.n[2] * x.area];
    if (x.area > most[g]!) { most[g] = x.area; planes[g]!.o = x.p[0]!; }
  });
  planes.forEach((g, k) => { g.n = unit(sum[k]!); });
  const folds = touch.map((t) => ({ ...t, a: of.get(info[t.a]!.i)!, b: of.get(info[t.b]!.i)! })).filter((t) => t.a !== t.b);
  return { planes, of, folds };
}

/**
 * Each plane of faces mapped flat on itself, one repeat each `tile` feet ([across, up]), from where it is in the ship:
 * across runs level along an upright or leaning plane and up runs up its slope (from `zFrom`); on a plane nearer level
 * than 45 degrees across is the ship's x and up its y, as seen from above. Faces of one plane agree wherever they are;
 * no face is stretched; at a fold the texture turns to the next plane (a box's edges). On planes square to the ship's
 * axes this is what mapping onto the axis planes gives.
 */
function onOwnPlane(faces: readonly Face[], pick: readonly number[], tile: readonly [number, number], zFrom = 0): UvAt {
  const { planes, of } = flats(faces, pick);
  const maps = planes.map(({ n }) => {
    const positive = (v: Vec3): Vec3 => { const a = v.map(Math.abs), k = a[0]! >= a[1]! - 1e-9 && a[0]! >= a[2]! - 1e-9 ? 0 : a[1]! >= a[2]! - 1e-9 ? 1 : 2; return v[k]! < 0 ? [-v[0], -v[1], -v[2]] : v; };
    const upright = Math.abs(n[2]) < Math.SQRT1_2;
    const u = positive(unit(upright ? cross([0, 0, 1], n) : [1 - n[0] * n[0], -n[0] * n[1], -n[0] * n[2]]));
    const w = cross(n, u), v: Vec3 = w[upright ? 2 : 1] < 0 ? [-w[0], -w[1], -w[2]] : w;
    return (p: Vec3): readonly [number, number] => [dot(p, u) / tile[0], (dot(p, v) - zFrom * v[2]) / tile[1]];
  });
  return (_, i) => { const g = of.get(i); return g === undefined ? null : maps[g]!; };
}

/**
 * A room's overhead: its level faces mapped from above (u along x, v along y, one repeat each `tile` feet), and every
 * leaning plane unfolded onto them about the edge it shares with a plane already laid, so no face is stretched and the
 * texture runs on across each of those folds. The planes are taken in the order of the longest shared edge, from the
 * level faces out; that leaves a break only on folds between two planes laid from different sides (the hips where
 * three planes meet at a point: a surface that doesn't unfold flat has to break somewhere), and the least length of
 * them this order can give. A plane that touches none laid before it is unfolded about the line where it would meet
 * the level `ceiling`.
 */
function unfolded(faces: readonly Face[], pick: readonly number[], tile: number, ceiling: number): UvAt {
  const { planes, of, folds } = flats(faces, pick);
  type Laid = { gu: Vec3; gv: Vec3; cu: number; cv: number };
  const level: Laid = { gu: [1 / tile, 0, 0], gv: [0, 1 / tile, 0], cu: 0, cv: 0 };
  const laid: (Laid | null)[] = planes.map((g) => (Math.abs(g.n[2]) > 0.9999 ? level : null));
  const at = (m: Laid, p: Vec3): [number, number] => [dot(m.gu, p) + m.cu, dot(m.gv, p) + m.cv];
  /** `m` turned about the line through `h` from a plane facing `from` onto one facing `to`. */
  const turned = (m: Laid, from: Vec3, to: Vec3, h: Vec3): Laid => {
    const k0 = cross(from, to), sin = Math.hypot(k0[0], k0[1], k0[2]), cos = dot(from, to), k = unit(k0);
    const turn = (g: Vec3): Vec3 => { if (sin < 1e-12) return g; const c = cross(k, g), kg = dot(k, g) * (1 - cos); return [g[0] * cos + c[0] * sin + k[0] * kg, g[1] * cos + c[1] * sin + k[1] * kg, g[2] * cos + c[2] * sin + k[2] * kg]; };
    const gu = turn(m.gu), gv = turn(m.gv), [u, v] = at(m, h);
    return { gu, gv, cu: u - dot(gu, h), cv: v - dot(gv, h) };
  };
  // Between each two planes: how much edge they share, and the longest stretch of it.
  const between = new Map<string, { a: number; b: number; len: number; best: Fold }>();
  for (const f of folds) {
    const a = Math.min(f.a, f.b), b = Math.max(f.a, f.b), k = `${a}|${b}`, x = between.get(k);
    if (!x) between.set(k, { a, b, len: f.len, best: f }); else { x.len += f.len; if (f.len > x.best.len) x.best = f; }
  }
  for (;;) {
    let next: { from: number; to: number; len: number; best: Fold } | null = null;
    for (const x of between.values()) {
      const from = laid[x.a] && !laid[x.b] ? x.a : laid[x.b] && !laid[x.a] ? x.b : -1;
      if (from >= 0 && (!next || x.len > next.len + 1e-9)) next = { from, to: from === x.a ? x.b : x.a, len: x.len, best: x.best };
    }
    if (!next) break;
    const h: Vec3 = [(next.best.p[0] + next.best.q[0]) / 2, (next.best.p[1] + next.best.q[1]) / 2, (next.best.p[2] + next.best.q[2]) / 2];
    laid[next.to] = turned(laid[next.from]!, planes[next.from]!.n, planes[next.to]!.n, h);
  }
  planes.forEach((g, k) => {
    if (laid[k]) return;
    // Up the plane's own slope to the ceiling's height: a point on the line where the two would meet.
    const up = unit([-g.n[0] * g.n[2], -g.n[1] * g.n[2], 1 - g.n[2] * g.n[2]]);
    const h: Vec3 = Math.abs(up[2]) < 1e-6 ? g.o : [g.o[0] + up[0] * (ceiling - g.o[2]) / up[2], g.o[1] + up[1] * (ceiling - g.o[2]) / up[2], ceiling];
    laid[k] = turned(level, [0, 0, g.n[2] < 0 ? -1 : 1], g.n, h);
  });
  return (_, i) => { const g = of.get(i); const m = g === undefined ? null : laid[g]; return m ? (p) => at(m, p) : null; };
}

/**
 * A flat face's stored UVs as a function of place: uv0 + the UVs' two slopes across its plane (from its largest
 * triangle). Null when the face has no area.
 */
function mappingOf(f: Face): ((p: Vec3) => readonly [number, number]) | null {
  let best: Face['tris'][number] | null = null, most = 0;
  for (const t of f.tris) { const a = triArea(t); if (a > most) { most = a; best = t; } }
  if (!best || most < 1e-9) return null;
  const [a, b, c] = [best[0]!, best[1]!, best[2]!];
  const e1 = sub(b.pos as Vec3, a.pos as Vec3), e2 = sub(c.pos as Vec3, a.pos as Vec3);
  const m11 = dot(e1, e1), m12 = dot(e1, e2), m22 = dot(e2, e2), det = m11 * m22 - m12 * m12;
  const slope = (d1: number, d2: number): Vec3 => { const x = (d1 * m22 - d2 * m12) / det, y = (d2 * m11 - d1 * m12) / det; return [e1[0] * x + e2[0] * y, e1[1] * x + e2[1] * y, e1[2] * x + e2[2] * y]; };
  const gu = slope(b.uv[0] - a.uv[0], c.uv[0] - a.uv[0]), gv = slope(b.uv[1] - a.uv[1], c.uv[1] - a.uv[1]);
  return (p) => { const r = sub(p, a.pos as Vec3); return [a.uv[0] + dot(gu, r), a.uv[1] + dot(gv, r)]; };
}
/**
 * The mapping of the faces a flat face lies among: those of `around` in its plane, facing its way, within a foot of
 * it, when they all hold one mapping (to a five-hundredth of a repeat at the face's corners). Null when there are none
 * or they disagree.
 */
function mappingRound(f: Face, around: readonly Face[]): ((p: Vec3) => readonly [number, number]) | null {
  const n = normal(f), o = pts(f)[0]!, own = pts(f);
  const lo = [0, 1, 2].map((k) => Math.min(...own.map((p) => p[k]!)) - 1), hi = [0, 1, 2].map((k) => Math.max(...own.map((p) => p[k]!)) + 1);
  const maps = around.filter((g) => {
    const q = pts(g), uv = g.tris.flat().map((v) => v.uv);
    return triArea(g.tris[0]!) > 1e-9 && dot(normal(g), n) > 0.9999 && q.every((p) => Math.abs(dot(sub(p, o), n)) < 1e-3)
      && q.some((p) => [0, 1, 2].every((k) => p[k]! >= lo[k]! && p[k]! <= hi[k]!))
      && uv.some((w) => Math.abs(w[0] - uv[0]![0]) > 1e-9 || Math.abs(w[1] - uv[0]![1]) > 1e-9); // textured, not painted flat
  }).map(mappingOf).filter((m): m is NonNullable<typeof m> => !!m);
  const first = maps[0];
  if (!first) return null;
  const same = maps.every((m) => own.every((p) => { const a = m(p), b = first(p); return Math.abs(a[0] - b[0]) < 0.002 && Math.abs(a[1] - b[1]) < 0.002; }));
  return same ? first : null;
}

/**
 * The wall panels' height: deck to ceiling (9.6 ft, ship.ts CEILING - DECK), so one repeat runs floor to ceiling and
 * the kick plate is on the deck on every wall. The image's trim band is its top 0.58 ft (materials/index.ts
 * wallPattern, trim 0.06 of the height), so it shows only where a wall reaches the ceiling: on the fore and aft walls'
 * upper pieces. The side walls stop under the lean, 8 ft above the deck (ship.ts WALL_TOP), and never show it. Every
 * band is at one height round a room.
 */
const WALL_HEIGHT_FT = CEILING - DECK;

export interface Finished extends Built {
  finish: string[];
  /** Each screen's layout and renderScreen options, as drawn. */
  screenOpts: Record<string, { layout: string; opts: Record<string, unknown> }>;
  /** Each seat plate's mount: its station, the plate's part, the mount part and its faces in it. */
  plateMounts: { key: string; plate: number; part?: number; faces: number[] }[];
}

/**
 * What each station's screen lists: words for that station's work, so no plate shows another station's (the style's
 * own filler is general engineering: COOLANT, GALLEY and the like). Original to this project.
 */
export const PLATE_LABELS: Readonly<Record<string, readonly string[]>> = {
  helm: ['IMPULSE', 'HEADING', 'SPEED', 'ATTITUDE', 'THRUSTERS', 'TRIM', 'ALTITUDE', 'DOCKING'],
  navigator: ['COURSE', 'BEARING', 'STAR CHART', 'RANGE', 'ETA', 'WAYPOINT', 'PLOT', 'DRIFT'],
  command: ['ALERT', 'HULL', 'SHIELDS', 'CREW', 'WARP', 'STATUS'],
  engineer: ['WARP DRIVE', 'CAPACITOR', 'POWER PLANT', 'FUEL', 'POWER GRID', 'FIELD COILS', 'RELAY', 'HEAT SINK'],
  command2: ['ALERT', 'HULL', 'SHIELDS', 'SENSORS', 'COMMS', 'CREW', 'LOGS', 'STATUS'],
  engineer2: ['LIFE SUPPORT', 'GRAVITY', 'ATMOSPHERE', 'SCRUBBER', 'HOLD', 'GALLEY', 'LIGHTING', 'AUX POWER'],
  transporter: ['ENERGIZE', 'LOCK', 'PAD 1', 'PAD 2', 'PAD 3', 'PAD 4', 'RANGE', 'CYCLE'],
  designer: ['HULL', 'DECKS', 'ROOMS', 'STRUCTURE', 'SYSTEMS', 'LAYOUT', 'REFIT', 'BLUEPRINT'],
};

/** Tints laid part-way over the textures: [colour, cover]. */
export const FINISH = {
  accent: [0.42, 0.50, 0.62], dark: [0.22, 0.24, 0.28], door: [0.72, 0.45, 0.22],
} as const satisfies Record<string, Colour>;
const COVER = { accent: 0.3, dark: 0.6, door: 0.35 } as const;

export function finishShip(opts: { version?: string | number } = {}): Finished {
  // Finished to the drawing, then scaled (the builder's SCALE) and the systems sized on the scaled hull, as buildShip does.
  const s = buildShip({ scale: 1, version: opts.version });
  let d: Design = s.design;
  const log: string[] = [];
  const run = (what: string, e: () => Edit | Edit[]): boolean => {
    try { const x = e(); d = applyEdits(d, Array.isArray(x) ? x : [x]).design; return true; } catch (err) { log.push(`REFUSED ${what}: ${(err as Error).message.slice(0, 300)}`); return false; }
  };
  const id = (k: string): number => s.ids[k] ?? -1;

  // ---- textures (generated; original drawings)
  const plating = generateTexture('aztecPlating', { seed: 2611, sizePx: 512, contrast: 1.7 });               // 48 ft tile
  const deck = generateTexture('deckPlating', { seed: 26, sizePx: 256 });
  const wall = generateTexture('wallPanels', { seed: 11, wall: [226, 224, 214], wallFt: WALL_HEIGHT_FT });
  const overhead = generateTexture('smoothHullPlating', { seed: 7, panelFt: 3, panels: 4, sizePx: 256, tone: [228, 229, 224] });
  // A light panel's face: a pale ribbed diffuser, drawn at full glow.
  const lamp = generateTexture('stripes', { colours: [[255, 253, 244], [216, 222, 226]], widths: [7, 1], sizePx: 64, tileFt: 1 });
  const LAMP: Colour = [0.96, 0.94, 0.86];
  const lampSel: { part: number; faces: number[] }[] = [];
  log.push(`textures: plating ${plating.size.join('x')} over ${plating.tileFt} ft; deck ${deck.size.join('x')} over ${deck.tileFt} ft; wall ${wall.size.join('x')} over ${wall.tileFt} ft; overhead ${overhead.size.join('x')} over ${overhead.tileFt} ft`);

  // ---- the hull family: one plating, three tints. The wraps are ship.ts's (before the cuts).
  const hullKeys = ['hull', 'spine', 'hornStbd', 'hornPort', 'pylonStbd', 'pylonPort', 'nacelles', 'lantern', 'drives'] as const;
  // The main hull, nacelles and lantern show the plating bare; spine, horns and pylons under a calm blue-grey; the drives dark.
  const bare = ['hull', 'nacelles', 'lantern'];
  for (const k of hullKeys) run(`${k} tint`, () => setFaceAttributes(id(k), 'all', { paint: bare.includes(k) ? null : k === 'drives' ? paint(FINISH.dark, COVER.dark) : paint(FINISH.accent, COVER.accent) }));

  // ---- rooms: floor, wall, ceiling by where each face lies; light panels and their recess sides stay painted.
  const sel = { floor: [] as { part: number; faces: number[] }[], wall: [] as { part: number; faces: number[] }[], ceiling: [] as { part: number; faces: number[] }[] };
  /** Each room's wall mapping, for what stands in its walls (the bulkhead door). */
  const roomWalls: Partial<Record<'cockpit' | 'cabin' | 'apse', UvAt>> = {};
  for (const room of ['cockpit', 'cabin', 'apse'] as const) {
    const rid = id(room), f = facesOf(d, rid);
    const kind = f.map((face) => {
      const z = pts(face).map((p) => p[2]), lo = Math.min(...z), hi = Math.max(...z), n = normal(face);
      if (hi < DECK + 0.01) return 'floor';
      if (lo > CEILING + 0.3) return 'light';
      if (lo > CEILING - 0.01 && hi > CEILING + 0.01) return 'recess';
      if (lo > CEILING - 0.01 || Math.abs(n[2]) > 0.2) return 'ceiling';
      return 'wall';
    });
    const of = (k: string): number[] => kind.map((x, i) => (x === k ? i : -1)).filter((i) => i >= 0);
    // The cockpit's raked walls sit under no ceiling light: a little glow keeps them from going black (a choice).
    run(`${room} walls`, () => setFaceAttributes(rid, of('wall'), { paint: null, selfIllumination: room === 'cockpit' ? 0.35 : 0.12 }));
    run(`${room} ceiling`, () => setFaceAttributes(rid, of('ceiling'), { paint: null, selfIllumination: 0.5 }));
    run(`${room} floor`, () => setFaceAttributes(rid, of('floor'), { paint: null }));
    // The charts first (they also set what nothing below replaces), then the UVs anchored to the ship: the floor and
    // the overhead seen from above, so every piece and fold of each agrees; the walls laid round the room from the deck.
    run(`${room} floor uv`, () => autoUV([{ part: rid, faces: of('floor') }], { tileFt: deck.tileFt }));
    run(`${room} wall uv`, () => autoUV([{ part: rid, faces: of('wall') }], { tileFt: wall.tileFt }));
    run(`${room} ceiling uv`, () => autoUV([{ part: rid, faces: of('ceiling') }], { tileFt: overhead.tileFt }));
    {
      const now = facesOf(d, rid);
      let faces = withUV(now, of('floor'), plan(deck.tileFt));
      faces = withUV(faces, of('ceiling'), unfolded(now, of('ceiling'), overhead.tileFt, CEILING));
      faces = withUV(faces, of('wall'), wallsRound(of('floor').map((i) => now[i]!), wall.tileFt, WALL_HEIGHT_FT));
      run(`${room} anchored uv`, () => replaceGeometry(rid, faces));
      roomWalls[room] = wallsRound(of('floor').map((i) => now[i]!), wall.tileFt, WALL_HEIGHT_FT);
    }
    if (of('light').length) {
      // The panel's top is the lit face (texture, full glow); the well's sides are pale and glow too, so the whole reads as a light.
      run(`${room} light panels`, () => setFaceAttributes(rid, of('light'), { paint: null, selfIllumination: 1 }));
      if (run(`${room} light uv`, () => autoUV([{ part: rid, faces: of('light') }], { tileFt: 1 }))) lampSel.push({ part: rid, faces: of('light') });
      run(`${room} light wells`, () => setFaceAttributes(rid, of('recess'), { paint: paint(LAMP), selfIllumination: 0.8 }));
    }
    sel.floor.push({ part: rid, faces: of('floor') }); sel.wall.push({ part: rid, faces: of('wall') }); sel.ceiling.push({ part: rid, faces: of('ceiling') });
    log.push(`${room}: ${of('floor').length} floor, ${of('wall').length} wall, ${of('ceiling').length} ceiling, ${of('light').length} light, ${of('recess').length} recess faces`);
  }

  // ---- the cabin's two wing walls (y 7.5 to 8.0 in the frames part): the wall panels, so they carry panel lines and
  // the accent band instead of standing blank.
  if (s.ids.frames) {
    const part = s.ids.frames;
    const on = (y: number): boolean => Math.abs(y - 7.5) < 1e-3 || Math.abs(y - 8.0) < 1e-3;
    const wing = facesOf(d, part).map((f, i) => (pts(f).every((p) => on(p[1]) && Math.abs(p[0]) > 4.9) ? i : -1)).filter((i) => i >= 0);
    run('wing walls paint', () => setFaceAttributes(part, wing, { paint: null, selfIllumination: 0.12 }));
    // Each face on its own plane, from the deck: the faces square to y hold u along x and v up from the deck, as the
    // cabin's own walls (the four pieces round each opening agree); the ends, the openings' sides, heads and sills
    // hold the panels across their own half foot of depth.
    if (run('wing walls uv', () => autoUV([{ part, faces: wing }], { tileFt: wall.tileFt }))) {
      const now = facesOf(d, part);
      run('wing walls anchored uv', () => replaceGeometry(part, withUV(now, wing, onOwnPlane(now, wing, [wall.tileFt, WALL_HEIGHT_FT], DECK))));
      sel.wall.push({ part, faces: wing });
    }
    log.push(`wing walls: ${wing.length} faces on the wall panels`);
  }

  // ---- furniture: consoles, desks and tables take the deck plating under their dark paint, seats the overhead's
  // smooth plating under theirs (the palette's own textures; no new slot).
  for (const [i, x] of s.fit.entries()) {
    const seat = x.kind === 'seat';
    run(`furniture ${i} tint`, () => setFaceAttributes(x.part, x.faces, { paint: paint(seat ? COLOURS.seat : COLOURS.console, seat ? 0.7 : 0.8) }));
    if (run(`furniture ${i} uv`, () => autoUV([{ part: x.part, faces: x.faces }], { tileFt: seat ? overhead.tileFt / 3 : deck.tileFt / 4 }))) {
      // Each face on its own plane, from where it is in the ship: faces of one plane agree, and none is stretched.
      const now = facesOf(d, x.part), t = seat ? overhead.tileFt / 3 : deck.tileFt / 4;
      run(`furniture ${i} anchored uv`, () => replaceGeometry(x.part, withUV(now, x.faces, onOwnPlane(now, x.faces, [t, t]))));
      (seat ? sel.ceiling : sel.floor).push({ part: x.part, faces: x.faces });
    }
  }
  log.push(`furniture: ${s.fit.reduce((n, x) => n + x.faces.length, 0)} faces of ${s.fit.length} sets on the deck and overhead textures`);

  // ---- doors: both faces in all eleven states. The bulkhead door takes the wall panels under its own tint; the
  // hatch's outer face the hull plating, the rest of it (treads, stringers, foot) the deck plating.
  const doorSel: { wall: { part: number; state: 'all' }[]; deck: { part: number; faces?: number[]; state: 'all' }[]; hull: { part: number; faces: number[]; state?: 'all' }[] } = { wall: [], deck: [], hull: [] };
  if (s.ids.d1) {
    const part = s.ids.d1;
    run('bulkhead door tint', () => setFaceAttributes(part, 'all', { paint: paint(FINISH.door, COVER.door) }, { state: 'all' }));
    if (run('bulkhead door uv', () => autoUV([{ part, state: 'all', include: 'all' }], { tileFt: wall.tileFt }))) {
      // Each leaf's face to a room takes that room's wall mapping, worked out where the door stands shut (state 0) and
      // kept in every state, so shut it reads as part of the wall on either side.
      const shut = facesOf(d, part, 0), mid = (ROOMS.cockpit.y0 + ROOMS.cabin.y1) / 2;
      const uvs = withUV(shut, shut.map((_, i) => i), (f, i) => {
        const n = normal(f);
        if (Math.abs(n[1]) < 0.7) return null;
        return (middle(f)[1] > mid ? roomWalls.cockpit : roomWalls.cabin)?.(f, i) ?? null;
      });
      for (let state = 0; state <= 10; state++) {
        const faces = facesOf(d, part, state).map((f, i) => ({ ...f, tris: f.tris.map((t, k) => t.map((v, c) => ({ ...v, uv: uvs[i]!.tris[k]![c]!.uv }))) }) as unknown as Face);
        run(`bulkhead door anchored uv ${state}`, () => replaceGeometry(part, faces, { state }));
      }
      doorSel.wall.push({ part, state: 'all' });
    }
  }
  if (s.ids.hatch) {
    const part = s.ids.hatch, f0 = facesOf(d, part, 0);
    const outer = f0.map((f, i) => (i < 6 && Math.max(...pts(f).map((p) => p[1])) <= Math.min(...f0.slice(0, 6).flatMap((g) => pts(g).map((p) => p[1]))) + 1e-6 ? i : -1)).filter((i) => i >= 0);
    const rest = f0.map((_, i) => i).filter((i) => !outer.includes(i));
    run('hatch tint', () => setFaceAttributes(part, rest, { paint: null }, { state: 'all' }));
    run('hatch outer tint', () => setFaceAttributes(part, outer, { paint: null }, { state: 'all' }));
    const outerOk = run('hatch outer uv', () => autoUV([{ part, faces: outer, state: 'all' }], { tileFt: plating.tileFt }));
    const restOk = run('hatch inner uv', () => autoUV([{ part, faces: rest, state: 'all' }], { tileFt: deck.tileFt }));
    if (outerOk) doorSel.hull.push({ part, faces: outer, state: 'all' });
    if (restOk) doorSel.deck.push({ part, faces: rest, state: 'all' });
    if (outerOk || restOk) {
      // Worked out where the hatch stands shut (state 0) and kept in every state; read after the charts above, so
      // what isn't replaced here keeps theirs.
      let shut = facesOf(d, part, 0);
      // The treads, stringers and foot each on its own plane, from where it is in the ship: faces of one plane agree
      // (the charts started the leaf's pieces at different places).
      if (restOk) shut = withUV(shut, rest, onOwnPlane(shut, rest, [deck.tileFt, deck.tileFt]));
      // The outer face is a piece of the transom when shut: it takes the mapping of the hull's faces it lies among, so
      // the plating there runs on across it at the transom's own scale. (Where the hull round it doesn't lie in its
      // plane on one mapping, it keeps its own chart at the plating's scale.)
      let joined = 0;
      if (outerOk) {
        const hull = facesOf(d, id('hull'));
        shut = withUV(shut, outer, (f) => {
          const at = mappingRound(f, hull);
          if (at) joined++;
          return at;
        });
      }
      for (let state = 0; state <= 10; state++) {
        const faces = facesOf(d, part, state).map((f, i) => ({ ...f, tris: f.tris.map((t, k) => t.map((v, c) => ({ ...v, uv: shut[i]!.tris[k]![c]!.uv }))) }) as unknown as Face);
        run(`hatch anchored uv ${state}`, () => replaceGeometry(part, faces, { state }));
      }
      log.push(`hatch: ${outer.length} outer faces on the hull plating (${joined} on the transom's own mapping), ${rest.length} on the deck plating, in every state`);
    }
  }
  // ---- a mild frame round the hatch's opening outside (the user: "a mild frame around the hatch would be nice"): the
  // shut hatch takes the transom's own plating, so only thin slivers at its sides showed where it is. Two jambs and a
  // head 0.2 ft wide, 0.03 ft clear of the opening and standing 0.02 to 0.08 ft proud of the transom (in front of it,
  // so no face of it lies in the transom's plane or the shut hatch's: geometry/coplanar.ts takes 0.002 ft as one
  // plane), on the hull plating under the accent tint, the hull family's quiet colour. No sill bar: the open leaf swings
  // down through the line under the sill. A Mesh: it isn't solid, blocks nothing and adds nothing to the hull's
  // collision shape (AuScMesh overrides none of AuScPart's IsInsideObstructionModel, IsPathBlocked, FacesInHullSilhouette
  // or HullExtents, which do nothing: OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:2294-2307, 2474-2491, 1861-1864,
  // 1994-2008), so walking, boarding and the ramp's voids are as they were.
  if (s.ids.hatch) {
    const shut = facesOf(d, s.ids.hatch, 0).flatMap(pts);
    const x0 = Math.min(...shut.map((p) => p[0])), x1 = Math.max(...shut.map((p) => p[0])), y = Math.min(...shut.map((p) => p[1]));
    const z0 = Math.min(...shut.map((p) => p[2])), z1 = Math.max(...shut.map((p) => p[2]));
    const CLEAR = 0.03, BAR = 0.2, NEAR = 0.02, PROUD = 0.08;
    const frame = new Shell()
      .box([x0 - CLEAR - BAR, y - PROUD, z0], [x0 - CLEAR, y - NEAR, z1 + CLEAR])
      .box([x1 + CLEAR, y - PROUD, z0], [x1 + CLEAR + BAR, y - NEAR, z1 + CLEAR])
      .box([x0 - CLEAR - BAR, y - PROUD, z1 + CLEAR], [x1 + CLEAR + BAR, y - NEAR, z1 + CLEAR + BAR])
      .faces();
    const before = new Set(d.parts.map((p) => p.id));
    if (run('hatch frame', () => addPartOfType('Mesh', { faces: frame }, undefined, { group: 'Hull' }))) {
      const part = d.parts.find((p) => !before.has(p.id))!.id;
      s.ids.hatchFrame = part;
      run('hatch frame tint', () => setFaceAttributes(part, 'all', { paint: paint(FINISH.accent, COVER.accent) }));
      if (run('hatch frame uv', () => autoUV([{ part }], { tileFt: plating.tileFt }))) {
        // Each face on its own plane at the plating's scale (a chart over a bar's narrow ends draws them out).
        const now = facesOf(d, part), all = now.map((_, i) => i);
        run('hatch frame anchored uv', () => replaceGeometry(part, withUV(now, all, onOwnPlane(now, all, [plating.tileFt, plating.tileFt]))));
        doorSel.hull.push({ part, faces: all });
      }
      log.push(`hatch frame: part ${part}, ${frame.length} faces, ${BAR} ft bars ${CLEAR} ft clear of the opening, ${NEAR} to ${PROUD} ft proud of the transom`);
    }
  }
  for (const k of ['gearNose', 'gearPort', 'gearStbd']) {
    const part = s.ids[k]; if (!part) continue;
    if (run(`${k} uv`, () => autoUV([{ part, state: 'all', include: 'all' }], { tileFt: deck.tileFt }))) doorSel.deck.push({ part, state: 'all' });
  }

  // ---- markings: few. Name and registry on each side of the crown, registry on the transom, the pad's word, the hatch's.
  // Laid before the screen plates: a mark reaches further in on surfaces sloping away from it (decal.ts), and the
  // starboard name otherwise landed on the designer's plate, which leans towards the starboard wall.
  try {
    const hull = facesOf(d, id('hull')).flatMap(pts);
    const sideX = Math.max(...hull.filter((p) => p[1] > 6 && p[1] < 16 && p[2] > DECK + 2 && p[2] < DECK + 5).map((p) => p[0]));
    const sternY = Math.min(...hull.filter((p) => p[0] > 6 && p[0] < 11 && p[2] > DECK + 2 && p[2] < DECK + 7).map((p) => p[1]));
    const dark: [number, number, number, number] = [26, 34, 48, 255];
    const name = generateTexture('lettering', { text: 'MARRAM LIGHT', font: 'lcars', colour: dark, sizePx: 256 });
    const reg = generateTexture('registry', { text: 'SHR-2611' });
    const exit = generateTexture('warningSign', { text: 'HATCH' });
    const padWord = generateTexture('lettering', { text: 'TRANSPORTER', font: 'lcars', colour: [255, 190, 60, 255], sizePx: 256 });
    const sized = (g: { size: readonly number[] }, w: number): [number, number] => [w, w * g.size[1]! / g.size[0]!];
    // Each side's name and registry go as near y 12 as they can while clearing every window and its frame on that side
    // by WINDOW_CLEAR_FT: the windows differ side to side (the starboard cabin window is forward of the port one), so
    // the name's place along the side does too; its height is the same on both.
    const WINDOW_CLEAR_FT = 0.3;
    const nameSize = sized(name, 9), regSize = sized(reg, 6), nameZ = DECK + 4.4, regZ = DECK + 3.0;
    const boxesOn = (m: number): { y0: number; y1: number; z0: number; z1: number }[] => d.parts
      .filter((p) => partTypeName(p.type) === 'Window' || (partTypeName(p.type) === 'Mesh' && p.header.group === 'Hull' && p.id !== s.ids.sensor))
      .map((p) => (p.faces ?? []).flatMap(pts)).filter((q) => q.length && q.every((v) => m * v[0] > 10))
      .map((q) => ({ y0: Math.min(...q.map((v) => v[1])), y1: Math.max(...q.map((v) => v[1])), z0: Math.min(...q.map((v) => v[2])), z1: Math.max(...q.map((v) => v[2])) }));
    const clearAt = (m: number, y: number): boolean => boxesOn(m).every((w) => [[nameSize, nameZ], [regSize, regZ]].every(([size, z]) => {
      // The decal's own triangles reach MARK_MARGIN_FT past the lettering (decal.ts clips each mark to its rectangle
      // plus that), so that is what clears the windows by WINDOW_CLEAR_FT.
      const [sw, sh] = (size as [number, number]).map((x) => x + 2 * MARK_MARGIN_FT) as [number, number], zc = z as number;
      return y + sw / 2 + WINDOW_CLEAR_FT <= w.y0 || y - sw / 2 - WINDOW_CLEAR_FT >= w.y1 || zc + sh / 2 + WINDOW_CLEAR_FT <= w.z0 || zc - sh / 2 - WINDOW_CLEAR_FT >= w.z1;
    }));
    const nameY = (m: number): number => {
      for (let k = 0; k <= 100; k++) for (const y of [12 - k * 0.1, 12 + k * 0.1]) if (clearAt(m, y)) return y;
      throw new Error(`no place along the ${m > 0 ? 'starboard' : 'port'} side clears its windows`);
    };
    const ys = { 1: nameY(1), [-1]: nameY(-1) } as Record<number, number>;
    log.push(`name and registry at y ${ys[1]!.toFixed(1)} to starboard, ${ys[-1]!.toFixed(1)} to port, clear of the windows by ${WINDOW_CLEAR_FT} ft`);
    const marks = [
      ...[1, -1].flatMap((m) => [
        { image: name.png, at: [m * sideX, ys[m]!, nameZ] as Vec3, up: [0, 0, 1] as Vec3, normal: [m, 0, 0] as Vec3, sizeFt: nameSize, depthFt: 3 },
        { image: reg.png, at: [m * sideX, ys[m]!, regZ] as Vec3, up: [0, 0, 1] as Vec3, normal: [m, 0, 0] as Vec3, sizeFt: regSize, depthFt: 3 },
      ]),
      { image: reg.png, at: [8.6, sternY, DECK + 5.2] as Vec3, up: [0, 0, 1] as Vec3, normal: [0, -1, 0] as Vec3, sizeFt: sized(reg, 5), depthFt: 2 },
      { image: exit.png, at: [-10.9, sternY, DECK + 8.0] as Vec3, up: [0, 0, 1] as Vec3, normal: [0, -1, 0] as Vec3, sizeFt: sized(exit, 3), depthFt: 2 },
      // The pad's word on the aft end of the cabin's runner (a Mesh: a mark lands only on Hull and Mesh faces, not on a
      // Room's floor), reading from the cabin, its top towards the pad; wholly on the runner, clear of the amber sill
      // strip at the arch (the runner starts 0.5 ft into the cabin, ship.ts).
      { image: padWord.png, at: [PAD[0], ROOMS.cabin.y0 + 0.5 + 0.25 + sized(padWord, 4)[1] / 2, DECK + 0.3] as Vec3, up: [0, -1, 0] as Vec3, normal: [0, 0, 1] as Vec3, sizeFt: sized(padWord, 4), depthFt: 1 },
    ];
    const layer = markingLayer(d, marks as never, { slot: 14, imagePx: 512 });
    d = applyEdits(d, [...layer.edits, setPaletteSlot(14, { texLibId: 0, image: layer.png, imageName: 'markings' } as never)]).design;
    log.push(`markings: ${marks.length} marks on one sheet in slot 14 at ${layer.pxPerFt.toFixed(1)} px per ft; side skin at x ${sideX.toFixed(2)}, transom at y ${sternY.toFixed(2)}${layer.notes.length ? `; ${layer.notes.join('; ').slice(0, 300)}` : ''}`);
  } catch (e) { log.push(`REFUSED markings: ${(e as Error).message.slice(0, 300)}`); }

  // ---- screens: LCARS on plates cut to the outline, one at each station's own place, read from its seat.
  const screens: { name: string; image: Uint8Array; part: number }[] = [];
  const screenOpts: Finished['screenOpts'] = {};
  const plateMounts: Finished['plateMounts'] = [];
  const top = (() => { try { return render(d, { view: 'top', textures: 'flat', labels: false, background: 'dark', look: 'preview', size: 256 } as never); } catch (e) { log.push(`REFUSED top view: ${(e as Error).message}`); return null; } })();
  const plate = (name: string, layout: string, title: string, at: Vec3, facing: Vec3, widthFt: number, px: readonly [number, number], distanceFt: number, extra: Record<string, unknown> = {}): void => {
    try {
      const opts = { width: px[0], height: px[1], title, seed: 2611 + screens.length, panelFt: Math.min(widthFt, widthFt * px[1] / px[0]), distanceFt, ...extra };
      const sc = renderScreen(layout as never, 'lcars', opts);
      screenOpts[name] = { layout, opts };
      const before = new Set(d.parts.map((p) => p.id));
      d = applyEdits(d, [addScreenPlate(sc as never, { at, facing, widthFt, slot: 12, group: 'Screens' })]).design;
      const part = d.parts.find((p) => !before.has(p.id))?.id;
      if (part === undefined) throw new Error('no plate added');
      screens.push({ name, image: (sc as { png: Uint8Array }).png, part });
      const notes = (sc as { notes?: string[] }).notes ?? [];
      log.push(`screen ${name}: ${layout} ${px.join('x')} px on ${widthFt} ft, read from ${distanceFt.toFixed(1)} ft${notes.length ? `; ${notes.join('; ').slice(0, 200)}` : ''}`);
    } catch (e) { log.push(`REFUSED screen ${name}: ${(e as Error).message.slice(0, 300)}`); }
  };
  const layouts: Record<string, [string, string]> = {
    helm: ['split', 'HELM'], navigator: ['readoutGrid', 'NAVIGATION'], command: ['schematic', 'MARRAM LIGHT'], engineer: ['readoutGrid', 'ENGINEERING'],
    command2: ['sidebarMenu', 'COMMAND'], engineer2: ['split', 'SYSTEMS'], transporter: ['keypad', 'TRANSPORTER'], designer: ['wallDisplay', 'DESIGN'],
  };
  // Each plate out of its operator's way: the helm's and the navigator's laid back 35 degrees beyond the quad, the
  // command's 30 degrees beyond its desk edge, the side and cabin stations' 60 degrees, the transporter's on the wall
  // behind its display, the designer's beside its display on the table (the user: "move the LCARS panels away some and
  // rotate them a bit so I can see past them"). Places and facings measured on the hand-fixed copy (V10 parts 91-98,
  // over the scale): `at` is the middle of the plate's back, `facing` its front. The side plates face up and inboard,
  // past the operator's shoulder, not at the eye.
  const PLATES: Record<string, { at: Vec3; facing: Vec3; widthFt: number }> = {
    helm: { at: [2.4, 38.371, 5.917], facing: [0, -0.5736, 0.8192], widthFt: 1.5 },
    navigator: { at: [-2.4, 38.371, 5.917], facing: [0, -0.5736, 0.8192], widthFt: 1.5 },
    command: { at: [0, 31.623, 6.96], facing: [0, -0.5, 0.866], widthFt: 1.5 },
    engineer: { at: [-12.862, 26, 6.43], facing: [0.866, 0, 0.5], widthFt: 1.5 },
    command2: { at: [12.862, 26, 6.43], facing: [-0.866, 0, 0.5], widthFt: 1.5 },
    engineer2: { at: [-6.2, 21.408, 6.43], facing: [0, -0.866, 0.5], widthFt: 1.5 },
    transporter: { at: [8.6, -4.544, 8.187], facing: [0, 0.9848, 0.1736], widthFt: 1.8 },
    // The designer's: V10's place mirrored to the display's right (+y), so it stands clear of the view ahead and to the
    // left (the final review: "cuts off the left of the view").
    designer: { at: [10.339, 20.16, 6.26], facing: [0.6411, -0.5099, 0.5736], widthFt: 1.8 },
  };
  const plateFacing: Record<string, { at: Vec3; facing: Vec3 }> = {};
  const platePart: Record<string, number> = {};
  for (const key of Object.keys(s.stations)) {
    const l = layouts[key], pl = PLATES[key], eye = s.screenEyes[key]; if (!l || !pl || !eye) continue;
    const el = Math.hypot(eye[0] - pl.at[0], eye[1] - pl.at[1], eye[2] - pl.at[2]);
    plateFacing[key] = { at: pl.at, facing: pl.facing };
    const n = screens.length;
    plate(key, l[0], l[1], pl.at, pl.facing, pl.widthFt, [252, 168], el, { labels: [...(PLATE_LABELS[key] ?? [])], ...(l[0] === 'schematic' && top ? { silhouette: top } : {}) });
    if (screens.length > n) platePart[key] = screens[screens.length - 1]!.part;
  }

  // ---- mounts: every seat plate held by something solid. Each takes the shortest of three: a post straight down to
  // the desk, table or dash under it; a bracket straight back from its back to the wall behind it; or, failing both
  // within MOUNT_REACH_FT, an arm from its back to its own station's display terminal. Each is a square strut from just
  // inside the plate to just inside what holds it. Sizes are choices.
  {
    const MOUNT_REACH_FT = 1.2, W = 0.16, INTO = 0.04;
    const holders = d.parts.filter((p) => ['Mesh', 'Room', 'Hull'].includes(partTypeName(p.type)) && p.header.group !== 'Screens');
    const tris = holders.flatMap((p) => (p.faces ?? []).flatMap((f) => f.tris.map((t) => t.map((v) => v.pos) as unknown as [Vec3, Vec3, Vec3])));
    const sub3 = (a: Vec3, b: Vec3): Vec3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    const add3 = (a: Vec3, b: Vec3, k = 1): Vec3 => [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k];
    const cross3 = (a: Vec3, b: Vec3): Vec3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    const dot3 = (a: Vec3, b: Vec3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    const unit3 = (a: Vec3): Vec3 => { const m = Math.hypot(a[0], a[1], a[2]) || 1; return [a[0] / m, a[1] / m, a[2] / m]; };
    /** How far along `dir` from `o` the first holder surface is (Moller-Trumbore); Infinity when none. */
    const cast = (o: Vec3, dir: Vec3): number => {
      let best = Infinity;
      for (const [a, b, c] of tris) {
        const e1 = sub3(b, a), e2 = sub3(c, a), h = cross3(dir, e2), det = dot3(e1, h);
        if (Math.abs(det) < 1e-12) continue;
        const s0 = sub3(o, a), u = dot3(s0, h) / det;
        if (u < 0 || u > 1) continue;
        const q = cross3(s0, e1), v = dot3(dir, q) / det;
        if (v < 0 || u + v > 1) continue;
        const t = dot3(e2, q) / det;
        if (t > 1e-4 && t < best) best = t;
      }
      return best;
    };
    /**
     * A square strut W across along a path from inside a plate: its first ring lies in the plate's own plane (`f` its
     * facing), a hundredth of a foot in from the plate's back, so no corner of it comes out of the plate's 0.04 ft;
     * every other ring is square to the path there.
     */
    const strut = (path: readonly Vec3[], f: Vec3): Face[] => {
      const ring = (p: Vec3, s1: Vec3, s2: Vec3): Vec3[] => [[-1, -1], [1, -1], [1, 1], [-1, 1]].map(([i, j]) => add3(add3(p, s1, (i! * W) / 2), s2, (j! * W) / 2));
      const first = unit3(sub3(path[1]!, path[0]!));
      // The first ring's sides in the plate, turned so the ring winds the same way as the rest (s1 x s2 along the path).
      let s1 = unit3(Math.abs(dot3(first, f)) > 0.99 ? cross3(f, [1, 0, 0]) : cross3(f, first));
      const s2f = cross3(f, s1);
      const rings = [ring(path[0]!, s1, dot3(f, first) < 0 ? [-s2f[0], -s2f[1], -s2f[2]] : s2f)];
      for (let i = 1; i < path.length; i++) {
        const into = unit3(sub3(path[i]!, path[i - 1]!)), out = i + 1 < path.length ? unit3(sub3(path[i + 1]!, path[i]!)) : into;
        const ax = unit3(add3(into, out));
        // Carried on from the ring before, square to the path here, so no side of the strut twists.
        s1 = unit3(sub3(s1, [ax[0] * dot3(s1, ax), ax[1] * dot3(s1, ax), ax[2] * dot3(s1, ax)]));
        rings.push(ring(path[i]!, s1, cross3(ax, s1)));
      }
      return new Shell().tube(rings).faces();
    };
    const all: Face[] = [];
    for (const [key, pid] of Object.entries(platePart)) {
      const pl = PLATES[key]!;
      const f = unit3(pl.facing), back = add3(pl.at, f, 0.01); // the middle of the plate, just in from its back
      const down = cast(back, [0, 0, -1]);
      const behind = unit3([-f[0], -f[1], 0]), wall = cast(back, behind);
      let path: Vec3[], to: Vec3, how: string;
      if (Math.min(down, wall) <= MOUNT_REACH_FT) {
        if (down <= wall) { to = add3(back, [0, 0, -1], down + INTO); how = `post ${down.toFixed(2)} ft down`; }
        else { to = add3(back, behind, wall + INTO); how = `bracket ${wall.toFixed(2)} ft back to the wall`; }
        path = [back, to];
      } else {
        const t = s.terminals.find((x) => x.key === key);
        const tf = t ? facesOf(d, t.part).filter((_, i) => t.housing.includes(i)).flatMap(pts) : [];
        if (!tf.length) { log.push(`REFUSED mount ${key}: nothing within ${MOUNT_REACH_FT} ft and no terminal`); continue; }
        const mid: Vec3 = [0, 1, 2].map((k) => tf.reduce((n2, q) => n2 + q[k]!, 0) / tf.length) as unknown as Vec3;
        // Behind the plate the whole way: from its back near the bottom edge straight down past that edge (down is behind
        // a plate that faces up at all), then to the terminal under it. The plate's up is square to its facing, as near
        // +z as that allows (addScreenPlate), and its height is its width over the image's aspect.
        const pu = unit3([-f[0] * f[2], -f[1] * f[2], 1 - f[2] * f[2]]), half = (pl.widthFt * 168 / 252) / 2;
        const from = add3(back, pu, -(half - 0.12));
        const below = add3(from, [0, 0, -1], 0.12 * pu[2] + 0.2);
        const nearest = tf.reduce((p, q) => (Math.hypot(...sub3(q, below)) < Math.hypot(...sub3(p, below)) ? q : p));
        to = add3(nearest, unit3(sub3(mid, nearest)), INTO);
        path = [from, below, to];
        how = `arm ${(Math.hypot(...sub3(below, from)) + Math.hypot(...sub3(to, below))).toFixed(2)} ft from behind its bottom edge, down and on to its terminal`;
      }
      const sf = strut(path, f);
      plateMounts.push({ key, plate: pid, faces: sf.map((_, i) => all.length + i) });
      all.push(...sf);
      log.push(`mount ${key}: ${how}`);
    }
    if (all.length) {
      const before = new Set(d.parts.map((p) => p.id));
      if (run('plate mounts', () => addPartOfType('Mesh', { faces: all }, undefined, { group: 'Cockpit' }))) {
        const part = d.parts.find((p) => !before.has(p.id))!.id;
        for (const m of plateMounts) m.part = part;
        run('plate mounts tint', () => setFaceAttributes(part, 'all', { paint: paint(COLOURS.console, 0.8) }));
        if (run('plate mounts uv', () => autoUV([{ part }], { tileFt: deck.tileFt / 4 }))) {
          // Each strut's sides on their own planes, as the furniture's, so they hold the texture at its scale.
          const now = facesOf(d, part), mine = all.map((_, i) => i);
          run('plate mounts anchored uv', () => replaceGeometry(part, withUV(now, mine, onOwnPlane(now, mine, [deck.tileFt / 4, deck.tileFt / 4]))));
          sel.floor.push({ part, faces: mine });
        }
      }
    }
  }
  // Door panels: one each side of the bulkhead door, to starboard of it as you face it, at hand height.
  plate('door-cockpit', 'doorPanel', 'CABIN', [-3.7, ROOMS.cockpit.y0 + 0.01, DECK + 4.6], [0, 1, 0], 0.6, [120, 200], 5);
  plate('door-cabin', 'doorPanel', 'COCKPIT', [3.7, ROOMS.cabin.y1 - 0.01, DECK + 4.6], [0, -1, 0], 0.6, [120, 200], 5);

  // ---- slot 0 is where every painted (flat colour, zero-UV) face samples: a plain white image, so paint shows as painted
  // and no stock library texture is used by accident.
  try {
    const white = generateTexture('stripes', { colours: [[255, 255, 255], [255, 255, 255]], widths: [1, 1], sizePx: 8, tileFt: 1 });
    d = applyEdits(d, [setPaletteSlot(0, { texLibId: 0, image: white.png, imageName: 'paint' } as never)]).design;
  } catch (e) { log.push(`REFUSED plain slot 0: ${(e as Error).message.slice(0, 300)}`); }

  // ---- each plate from its own seat: does it face the eye, how far off square, how wide it looks. (At the plate's own place and facing.)
  for (const [key, sid] of Object.entries(s.stations)) {
    const f = facesOf(d, sid)[0], eye = s.eyes[key]; if (!f || !layouts[key]) continue;
    const c = plateFacing[key]?.at ?? middle(f), n = plateFacing[key]?.facing ?? normal(f);
    if (!eye) { log.push(`plate ${key}: no seated eye recorded (a standing or bench station); not measured`); continue; }
    const v = [eye[0] - c[0], eye[1] - c[1], eye[2] - c[2]], dist = Math.hypot(v[0]!, v[1]!, v[2]!);
    const cos = (v[0]! * n[0] + v[1]! * n[1] + v[2]! * n[2]) / dist;
    log.push(`plate ${key}: ${cos > 0 ? 'faces its seat' : 'FACES AWAY from its seat'}, ${(Math.acos(Math.min(1, Math.abs(cos))) * 180 / Math.PI).toFixed(0)} deg off square, ${dist.toFixed(1)} ft from the eye, ${(2 * Math.atan(0.75 / dist) * 180 / Math.PI * Math.abs(cos)).toFixed(0)} deg wide as seen${Math.abs(cos) < 0.5 ? ' (SHALLOW)' : ''}`);
  }

  // ---- linings: a face cut after its part's wrap (window and door linings) keeps a smeared mapping. Each face still
  // stretched past 3 is laid flat on its own, until none is left.
  for (const k of hullKeys) {
    let moved = 0;
    for (let pass = 0; pass < 3; pass++) {
      let bad: number[] = [];
      try { bad = [...new Set(uvReport(d, [{ part: id(k) }] as never, 512).stretched.map((x) => x.ref.face))]; } catch { break; }
      if (!bad.length) break;
      if (!run(`${k} linings`, () => autoUV([{ part: id(k), faces: bad }], { tileFt: plating.tileFt, projection: 'charts' }))) break;
      moved += bad.length;
    }
    if (moved) log.push(`linings ${k}: ${moved} faces laid flat`);
  }

  // ---- the palette, planned in one pass
  try {
    // A whole-part selection leaves out "overlays": faces just off a larger face facing the same way (uv.ts), whatever
    // part that face belongs to. The ramp's barrier ends 0.05 ft behind the transom, so the transom's two faces under
    // the hatch were taken as overlays on it and left on slot 0, a flat pale patch. A barrier, a void and a path are
    // never drawn in the finished ship (IsVisibleInFinalModel is false for AuScBarrier, AuScVoid and AuScPath:
    // OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:12589, 11637, 12095), so the hull faces left out only because of one are
    // named by index, which lays them out.
    const overlaid = (x: Design, part: number): Set<number> => new Set(uvReport(x, [{ part }] as never, 512).skipped.filter((f) => /overlay/.test(f.why)).map((f) => f.ref.face));
    const drawn: Design = { ...d, parts: d.parts.filter((p) => !/Void$|^Path|^Barrier$/.test(partTypeName(p.type))) };
    const hullSel: { part: number; faces?: number[] }[] = hullKeys.flatMap((k) => {
      const real = overlaid(drawn, id(k)), off = [...overlaid(d, id(k))].filter((i) => !real.has(i));
      if (off.length) log.push(`${k}: ${off.length} faces just off a barrier or void, not an overlay on anything drawn, given the plating`);
      return off.length ? [{ part: id(k) }, { part: id(k), faces: off }] : [{ part: id(k) }];
    });
    const plan = planPalette(d, [
      { name: 'plating', image: plating.png, tiles: true, faces: [...hullSel, ...doorSel.hull] },
      { name: 'deck', image: deck.png, tiles: true, faces: [...sel.floor, ...doorSel.deck] },
      { name: 'wall', image: wall.png, tiles: true, faces: [...sel.wall, ...doorSel.wall] },
      { name: 'overhead', image: overhead.png, tiles: true, faces: sel.ceiling },
      { name: 'lamp', image: lamp.png, tiles: true, faces: lampSel },
      ...screens.map((x) => ({ name: `screen ${x.name}`, image: x.image, tiles: false, shareColours: 'screens', faces: [{ part: x.part, include: 'all' }] })),
      // 1024 px sheets, the planner's default when this gate was built (2048 since Surface A Task 3), so its output holds.
    ] as never, { replaceSlots: [2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], maxSheetPx: 1024 });
    d = applyEdits(d, plan.edits).design;
    for (const sl of plan.slots) log.push(`slot: ${JSON.stringify(sl).slice(0, 260)}`);
    log.push(`palette: ${plan.usedSlots} slots used; palette memory share ${plan.memoryShare.toFixed(4)}, design ${plan.designMemoryShare?.toFixed(4) ?? '?'}, compressed ${plan.compressedShare.toFixed(4)}`);
    for (const n of plan.notes) log.push(`plan note: ${n.slice(0, 260)}`);
  } catch (e) { log.push(`REFUSED palette: ${(e as Error).message.slice(0, 600)}`); }

  // ---- what each textured selection's stretch is (limit 1.5)
  const stretch = (what: string, faces: readonly { part: number; faces?: number[]; state?: 'all' }[], px: number): void => {
    try { const r = uvReport(d, faces as never, px); log.push(`stretch ${what}: ${r.faces} faces, mean ${r.stretch.toFixed(3)}, worst ${r.maxStretch.toFixed(2)}${r.maxStretch > 1.5 ? ' OVER 1.5' : ''}, skipped ${r.skipped.length}`); } catch (e) { log.push(`stretch ${what}: ${(e as Error).message.slice(0, 200)}`); }
  };
  for (const k of hullKeys) stretch(k, [{ part: id(k) }], 512);
  try { const all = hullKeys.flatMap((k) => uvReport(d, [{ part: id(k) }] as never, 512).stretched); log.push(`faces stretched past 3 on the hull parts: ${all.length}${all.length ? `, worst ${Math.max(...all.map((x) => x.stretch)).toFixed(1)}` : ''}`); } catch (e) { log.push(`stretched count: ${(e as Error).message.slice(0, 120)}`); }
  stretch('floors', sel.floor, 256); stretch('walls', sel.wall, 256); stretch('ceilings', sel.ceiling, 256);
  if (s.ids.d1) stretch('bulkhead door', [{ part: s.ids.d1, state: 'all' }], 256);
  if (s.ids.hatch) stretch('hatch', [{ part: s.ids.hatch, state: 'all' }], 256);
  try { for (const r of slotReport(d)) log.push(`slotReport: ${JSON.stringify(r).slice(0, 240)}`); } catch (e) { log.push(`slotReport: ${(e as Error).message}`); }
  log.push(`parts: ${d.parts.length}; decals ${d.parts.filter((p) => partTypeName(p.type) === 'Decal').length}`);
  d = applyEdits(d, [scaleShip(SCALE)]).design;
  const sys = sizeSystems(d, s.stations.engineer ?? 0);
  run('system volumes', () => sys.edit);
  const up = (r: Record<string, Vec3>): Record<string, Vec3> => Object.fromEntries(Object.entries(r).map(([k, e]) => [k, [e[0] * SCALE, e[1] * SCALE, e[2] * SCALE] as Vec3]));
  return { ...s, design: d, screenOpts, plateMounts, eyes: up(s.eyes), screenEyes: up(s.screenEyes), volumes: sys.volumes, warp: sys.warp, finish: log };
}
