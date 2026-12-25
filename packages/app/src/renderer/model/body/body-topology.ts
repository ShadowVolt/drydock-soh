// SPDX-License-Identifier: MIT
// A body's points, lines and areas as the welded view that edit mode picks on (shared/packed-topology.ts): an area is a face, whatever small faces it is divided into,
// and a line an edge with the curve it is drawn as. And what the pickers and the overlay ask of it: its lines' places and its areas' middles by number, the edges of the
// small faces, and the edges of the cuts in a part.
//
// No curve is worked out here. All places are the core's (api.bodyView), and what is made of them is only chosen among them.
import * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import type { Topology } from '../../../shared/packed-topology';

type Skin = NonNullable<Topology['skin']>;
type CutEdges = NonNullable<Topology['cuts']>;

/** What a topology has beside the view's own lists. The functions are asked once, when somebody wants it. */
export interface TopologyMore {
  readonly of?: Topology['of'];
  /** The skin as the part has it, where it isn't the view's, as cuts are taken out of it. */
  skin?(): Skin;
  /** By place in `view.areaIds`, the stored faces on the area. */
  stored?(): readonly (readonly number[])[];
  cuts?(): CutEdges;
}

/** `make`, asked the first time alone. */
function once<T>(make: () => T): () => T {
  let made: { readonly value: T } | null = null;
  return () => (made ??= { value: make() }).value;
}

/** Two places nearer than this are one point, in feet. */
const SAME_FT = 1e-5;
const placeAt = (a: ArrayLike<number>, i: number): api.Vec3 => [a[3 * i]!, a[3 * i + 1]!, a[3 * i + 2]!];

/**
 * The topology of what a body looks like. A face's index is the area's place in `view.areaIds`, an edge's the line's in `view.lineIds` and a point's its own in
 * `view.pointIds`. Its rings go round as stored faces do, clockwise from outside, so whoever reads a normal from a topology needn't know which kind it is. `corners` are the
 * area's triangles over its ring, which the drawn skin has nothing to do with (`skin`).
 */
export function bodyTopology(view: api.BodyView, more: TopologyMore = {}): Topology {
  const points = Array.from(view.pointIds, (_, i) => placeAt(view.points, i));
  const edges = Array.from(view.lineIds, (_, e): [number, number] => [view.ends[2 * e]!, view.ends[2 * e + 1]!]);
  const curves = Array.from(view.lineIds, (_, e) => {
    const from = view.curveFrom[e]!;
    return Array.from({ length: view.curveFrom[e + 1]! - from }, (_x, k) => placeAt(view.curves, from + k));
  });
  const faces = Array.from(view.areaIds, (_, f) => Array.from(view.rings.subarray(view.ringFrom[f]!, view.ringFrom[f + 1]!)).reverse());
  const own: Skin = { positions: view.positions, face: view.area };
  const [skin, stored, cuts] = [once(more.skin ?? (() => own)), once(more.stored ?? (() => [])), once(more.cuts ?? (() => []))];
  return {
    points,
    edges,
    faces,
    corners: faces.map((ring) => trianglesOf(points, ring)),
    face: faces.map((_, f) => f),
    inner: [],
    curves,
    hard: view.hard,
    areas: Array.from(view.areaIds),
    ids: { points: view.pointIds, lines: view.lineIds },
    ...(more.of ? { of: more.of } : {}),
    get skin() {
      return skin();
    },
    get stored() {
      return stored();
    },
    get cuts() {
      return cuts();
    },
  };
}

/** Whether it is a body that a part was cut with: it is seen and picked through the ship, and what is done to it moves nothing of the part. */
export const isCutter = (t: Pick<Topology, 'of'>): boolean => t.of !== undefined && t.of.cut !== null;

/** A ring's triangles by its points, wound as it is. */
function trianglesOf(points: readonly api.Vec3[], ring: readonly number[]): [number, number, number][] {
  if (ring.length < 3) return [];
  if (ring.length === 3) return [[ring[0]!, ring[1]!, ring[2]!]];
  const [n, u, v] = [new THREE.Vector3(), new THREE.Vector3(), new THREE.Vector3()];
  const at = ring.map((i) => new THREE.Vector3(...points[i]!));
  at.forEach((p, i) => n.add(u.copy(p).cross(at[(i + 1) % at.length]!)));
  if (n.lengthSq() === 0) return ring.slice(2).map((c, i) => [ring[0]!, ring[i + 1]!, c]);
  n.normalize();
  u.set(Math.abs(n.x) < 0.9 ? 1 : 0, Math.abs(n.x) < 0.9 ? 0 : 1, 0).cross(n).normalize();
  v.copy(n).cross(u);
  // Counterclockwise in (u, v), as n is the ring's own way round.
  const flat = at.map((p) => new THREE.Vector2(p.dot(u), p.dot(v)));
  return THREE.ShapeUtils.triangulateShape(flat, []).map((t) => {
    const [a, b, c] = t as [number, number, number];
    const turn = (flat[b]!.x - flat[a]!.x) * (flat[c]!.y - flat[a]!.y) - (flat[b]!.y - flat[a]!.y) * (flat[c]!.x - flat[a]!.x);
    return turn < 0 ? [ring[a]!, ring[c]!, ring[b]!] : [ring[a]!, ring[b]!, ring[c]!];
  });
}

// ------------------------------------------------------------------ its places, by number

/** A body's places in one list, for tests that go by a place's number (what is in sight, what a cut of the view keeps). */
export interface DrawnPlaces {
  /** Its points first, under their own numbers; then the places its lines are drawn through; then the middle of each area. */
  readonly points: readonly api.Vec3[];
  /** Where each line's places begin, and the end of the last. */
  readonly from: readonly number[];
  /** Where the areas' middles begin. */
  readonly middles: number;
}
const placed = new WeakMap<object, DrawnPlaces>();

/** The places of a body's topology; null for a topology of faces, whose edges are straight from point to point. */
export function drawnPlaces(t: Pick<Topology, 'points' | 'curves' | 'faces' | 'skin'>): DrawnPlaces | null {
  if (!t.curves) return null;
  let d = placed.get(t);
  if (!d) {
    const points: api.Vec3[] = [...t.points] as api.Vec3[];
    const from: number[] = [];
    for (const c of t.curves) {
      from.push(points.length);
      for (const p of c) points.push(p);
    }
    from.push(points.length);
    const middles = points.length;
    for (const m of middlesOf(t)) points.push(m);
    placed.set(t, (d = { points, from, middles }));
  }
  return d;
}

/** The way from point `a` to point `b`, given by their places, as it is drawn: along the body's line between them where there is one, else straight. */
export function wayBetween(t: Pick<Topology, 'edges' | 'points' | 'curves'>, a: api.Vec3, b: api.Vec3): (readonly [api.Vec3, api.Vec3])[] {
  const at = (i: number, p: api.Vec3): boolean => t.points[i]!.every((x, k) => Math.abs(x - p[k]!) < SAME_FT);
  const e = t.edges.findIndex(([i, j]) => (at(i, a) && at(j, b)) || (at(i, b) && at(j, a)));
  const c = t.curves?.[e];
  return c ? c.slice(1).map((p, i) => [c[i]!, p] as const) : [[a, b]];
}

/** By area, a place on it near its middle: the middle of the triangle nearest to the mean of all of them. */
function middlesOf(t: Pick<Topology, 'points' | 'faces' | 'skin'>): api.Vec3[] {
  const n = t.faces.length;
  const { positions: p, face } = t.skin ?? { positions: [], face: [] };
  const mean = new Float64Array(4 * n);
  const middle = (k: number): api.Vec3 => [(p[9 * k]! + p[9 * k + 3]! + p[9 * k + 6]!) / 3, (p[9 * k + 1]! + p[9 * k + 4]! + p[9 * k + 7]!) / 3, (p[9 * k + 2]! + p[9 * k + 5]! + p[9 * k + 8]!) / 3];
  const [a, b, c] = [new THREE.Vector3(), new THREE.Vector3(), new THREE.Vector3()];
  for (let k = 0; k < face.length; k++) {
    a.fromArray(p as number[], 9 * k);
    const size = b.fromArray(p as number[], 9 * k + 3).sub(a).cross(c.fromArray(p as number[], 9 * k + 6).sub(a)).length();
    const at = 4 * face[k]!;
    middle(k).forEach((x, i) => (mean[at + i]! += x * size));
    mean[at + 3]! += size;
  }
  const best = new Array<api.Vec3 | null>(n).fill(null);
  const least = new Float64Array(n).fill(Infinity);
  for (let k = 0; k < face.length; k++) {
    const [f, m] = [face[k]!, middle(k)];
    const w = mean[4 * f + 3]! || 1;
    const far = Math.hypot(m[0] - mean[4 * f]! / w, m[1] - mean[4 * f + 1]! / w, m[2] - mean[4 * f + 2]! / w);
    if (far < least[f]!) [least[f], best[f]] = [far, m];
  }
  // One with nothing of it left in the part, as where it was cut away: the mean of its ring.
  return best.map((m, f) => {
    if (m) return m;
    const ring = t.faces[f]!;
    return [0, 1, 2].map((i) => ring.reduce((s, q) => s + t.points[q]![i]!, 0) / Math.max(1, ring.length)) as unknown as api.Vec3;
  });
}

// ------------------------------------------------------------------ its small faces

/** A place as the drawing has it, so that one from the skin and one from a line are told to be the same. */
const key = (p: ArrayLike<number>, i: number): string => `${Math.fround(p[i]!)},${Math.fround(p[i + 1]!)},${Math.fround(p[i + 2]!)}`;
const pairOf = (a: string, b: string): string => (a < b ? `${a};${b}` : `${b};${a}`);

/** The sides of the small faces of a body that aren't on its lines, each once, two places a side: what Show Triangles draws. Those of faces that `leave` says yes to are left out. */
export function skinLines(t: Topology, leave: (face: number) => boolean = () => false): Float32Array {
  const { positions: p, face } = t.skin ?? { positions: [], face: [] };
  const had = new Set<string>();
  for (const c of t.curves ?? []) for (let i = 1; i < c.length; i++) had.add(pairOf(key(c[i - 1]!, 0), key(c[i]!, 0)));
  const out: number[] = [];
  for (let k = 0; k < face.length; k++) {
    if (leave(face[k]!)) continue;
    for (let i = 0; i < 3; i++) {
      const [a, b] = [9 * k + 3 * i, 9 * k + 3 * ((i + 1) % 3)];
      const side = pairOf(key(p, a), key(p, b));
      if (had.has(side)) continue;
      had.add(side);
      out.push(p[a]!, p[a + 1]!, p[a + 2]!, p[b]!, p[b + 1]!, p[b + 2]!);
    }
  }
  return Float32Array.from(out);
}

// ------------------------------------------------------------------ the part it is in

/** By place in `areas`, the stored faces that lie on each: of the body itself, or, with `cut`, of the body that step was made with. */
export function storedOn(on: api.BodyFaces, areas: ArrayLike<number>, cut: number | null): number[][] {
  const out = Array.from({ length: areas.length }, (): number[] => []);
  const place = new Map(Array.from(areas, (id, i) => [id, i]));
  const of = cut === null ? on.area : on.cutArea;
  for (let f = 0; f < of.length; f++) {
    if (of[f] === 0 || (cut !== null && on.cut[f] !== cut)) continue;
    const i = place.get(of[f]!);
    if (i !== undefined) out[i]!.push(f);
  }
  return out;
}

/** The skin of a body as its part has it, with its cuts taken out: the triangles of the stored faces that lie on its areas. `stored`: by area. */
export function skinInPart(faces: readonly api.Face[], stored: readonly (readonly number[])[]): Skin {
  const positions: number[] = [];
  const face: number[] = [];
  stored.forEach((fs, i) => {
    for (const f of fs) {
      for (const t of faces[f]?.tris ?? []) {
        face.push(i);
        for (const c of t) positions.push(c.pos[0], c.pos[1], c.pos[2]);
      }
    }
  });
  return { positions: Float32Array.from(positions), face };
}

/** The edges of a part's faces `t` where a cut meets the body or two walls of cuts meet: `on` says what each stored face lies on. */
export function cutEdges(t: Pick<Topology, 'points' | 'edges' | 'corners'>, on: api.BodyFaces): CutEdges {
  const n = t.points.length;
  const side = (a: number, b: number): number => Math.min(a, b) * n + Math.max(a, b);
  const beside = new Map<number, { readonly on: Set<string>; step: number }>(t.edges.map(([a, b]) => [side(a, b), { on: new Set(), step: 0 }]));
  t.corners.forEach((tris, f) => {
    const [step, area] = on.cut[f] ? [on.cut[f]!, on.cutArea[f]!] : [0, on.area[f] ?? 0];
    for (const c of tris) {
      for (let i = 0; i < 3; i++) {
        const e = beside.get(side(c[i]!, c[(i + 1) % 3]!));
        if (!e) continue;
        e.on.add(`${step}/${area}`);
        if (step) e.step = step;
      }
    }
  });
  return t.edges.flatMap(([a, b]) => {
    const e = beside.get(side(a, b))!;
    return e.step && e.on.size > 1 ? [{ a: t.points[a]! as api.Vec3, b: t.points[b]! as api.Vec3, step: e.step }] : [];
  });
}
