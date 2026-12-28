// SPDX-License-Identifier: MIT
// Where a part is open: its open edges, those that meet put together as one place, in words. A part of closed shapes is open
// where a face is missing; the game's inside test, the hull volume and the join check then can't take it for a solid.
import { facesOf, loosePieces, openEdges, type Design, type Face, type Vec3 } from '@drydock-soh/core/api';
import { feetText, partText, placeText } from './part-words';
import { questions, type Pair } from './questions';

type Edge = ReturnType<typeof openEdges>[number];

export interface OpenPlace {
  readonly edges: readonly Edge[];
  /** The middle of the box round them, and its two longest sides. */
  readonly at: Vec3;
  readonly size: readonly [number, number];
}

/** A corner, for corners that are one: to a thousandth of a foot. */
const cornerKey = (p: Vec3): string => p.map((x) => Math.round(x * 1000) + 0).join();
const edgeKey = (e: Edge): string => [cornerKey(e.a), cornerKey(e.b)].sort().join('|');

/** The edges that meet, together; the largest place first. */
function placesOf(edges: readonly Edge[]): OpenPlace[] {
  const root = new Map<string, string>();
  const find = (k: string): string => {
    let r = k;
    while (root.get(r) !== undefined && root.get(r) !== r) r = root.get(r)!;
    root.set(k, r);
    return r;
  };
  for (const e of edges) root.set(find(cornerKey(e.a)), find(cornerKey(e.b)));
  const groups = new Map<string, Edge[]>();
  for (const e of edges) {
    const k = find(cornerKey(e.a));
    const list = groups.get(k);
    if (list) list.push(e);
    else groups.set(k, [e]);
  }
  return [...groups.values()]
    .map((list): OpenPlace => {
      const lo = [0, 1, 2].map((k) => list.reduce((n, e) => Math.min(n, e.a[k]!, e.b[k]!), Infinity));
      const hi = [0, 1, 2].map((k) => list.reduce((n, e) => Math.max(n, e.a[k]!, e.b[k]!), -Infinity));
      const [long, wide] = lo.map((x, k) => hi[k]! - x).sort((a, b) => b - a) as [number, number];
      return { edges: list, at: lo.map((x, k) => (x + hi[k]!) / 2) as unknown as Vec3, size: [long, wide] };
    })
    .sort((a, b) => b.size[0] * b.size[1] - a.size[0] * a.size[1] || b.size[0] - a.size[0]);
}

export const openPlaces = (faces: readonly Face[]): OpenPlace[] => placesOf(openEdges(faces));

/** Whether all the points lie in one plane, to a hundredth of a foot. */
function isFlat(points: readonly Vec3[]): boolean {
  const from = (a: Vec3) => (b: Vec3): Vec3 => [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
  const cross = (a: Vec3, b: Vec3): Vec3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
  const length = (a: Vec3): number => Math.hypot(a[0], a[1], a[2]);
  const rel = points.map(from(points[0]!));
  // The two points farthest apart from the first and from that line give the plane.
  const u = rel.reduce((a, b) => (length(b) > length(a) ? b : a));
  const n = rel.map((p) => cross(u, p)).reduce((a, b) => (length(b) > length(a) ? b : a));
  const size = length(n);
  return size === 0 || rel.every((p) => Math.abs(p[0] * n[0] + p[1] * n[1] + p[2] * n[2]) <= 0.01 * size);
}

/** The places open now that weren't, less those of flat sheets: a flat piece that had an open edge before is open by its make. */
export function newlyOpen(before: readonly Face[], now: readonly Face[]): OpenPlace[] {
  const were = openEdges(before);
  const had = new Set(were.map(edgeKey));
  const fresh = openEdges(now).filter((e) => !had.has(edgeKey(e)));
  if (!fresh.length || !were.length) return placesOf(fresh);
  const ends = new Set(were.flatMap((e) => [cornerKey(e.a), cornerKey(e.b)]));
  const sheets = new Set<string>();
  for (const piece of loosePieces(before)) {
    const points = piece.flatMap((f) => before[f]!.tris.flatMap((t) => t.map((c) => c.pos)));
    const corners = points.map(cornerKey);
    if (corners.some((k) => ends.has(k)) && isFlat(points)) for (const k of corners) sheets.add(k);
  }
  return placesOf(fresh.filter((e) => !sheets.has(cornerKey(e.a))));
}

/** Whether a part with faces is no closed solid. A hull that a window or a door opened counts as it was before. */
export function isOpen(on: Pair, id: number): boolean {
  try {
    return questions.volumes(on, [id]).parts.some((p) => p.m3 === null);
  } catch {
    return false;
  }
}

/** openPlaces of a part, none where its faces can't be had. */
export function placesIn(d: Design, id: number): OpenPlace[] {
  try {
    return openPlaces(facesOf(d, id));
  } catch {
    return [];
  }
}

const count = (n: number, one: string): string => `${n} ${n === 1 ? one : `${one}s`}`;
/** "4 edges round (5.0, 5.0, 10.0), 10.0 by 10.0 ft" */
export const placeWords = (p: OpenPlace): string =>
  `${count(p.edges.length, 'edge')} round ${placeText(p.at)}, ${feetText(p.size[0]).replace(/ ft$/, '')} by ${feetText(p.size[1])}`;
/** Its edges by their ends: one round from corner to corner where they make one, else each by itself. At most `most`. */
export function edgesText({ edges }: OpenPlace, most = 12): string {
  // A long rim isn't gone round: its first edges say as much.
  const left = edges.length > 500 ? edges.slice(0, most + 1) : [...edges];
  const round: Vec3[] = [left[0]!.a, left.shift()!.b];
  for (;;) {
    const end = cornerKey(round.at(-1)!);
    const i = left.findIndex((e) => cornerKey(e.a) === end || cornerKey(e.b) === end);
    if (i < 0) break;
    const [e] = left.splice(i, 1) as [Edge];
    round.push(cornerKey(e.a) === end ? e.b : e.a);
  }
  if (!left.length && edges.length <= 500) return `${round.slice(0, most + 1).map(placeText).join(' to ')}${round.length > most + 1 ? ` and ${round.length - most - 1} more` : ''}`;
  return `${edges.slice(0, most).map((e) => `${placeText(e.a)} to ${placeText(e.b)}`).join('; ')}${edges.length > most ? `; and ${edges.length - most} more` : ''}`;
}
/** "2 places: ...; ...": the first `most`, and how many more. */
export const placesText = (places: readonly OpenPlace[], most = 3, more = ''): string =>
  `${places.length}${more} place${places.length === 1 ? '' : 's'}: ${places.slice(0, most).map(placeWords).join('; ')}${places.length > most ? `; and ${places.length - most} more` : ''}`;

/** The parts of a step that its deletions left open, those the join check found among them, and where: a line each. */
export function openedLines(before: Pair, now: Pair, found: readonly number[], cut: readonly number[]): string[] {
  const names = now.companion.names;
  const lines: string[] = [];
  for (const id of [...new Set([...found, ...cut])].slice(0, 4)) {
    const known = found.includes(id);
    if (!known && !isOpen(now, id)) continue;
    const again = !known && isOpen(before, id);
    let places: OpenPlace[] = [];
    try {
      places = again ? newlyOpen(facesOf(before.design, id), facesOf(now.design, id)) : placesIn(now.design, id);
    } catch {
      // A part that wasn't there before, or has no faces of its own.
    }
    if (places.length) lines.push(`${partText(names, id).replace(/^p/, 'P')} is open now at ${placesText(places, 3, again ? ' more' : '')}.`);
  }
  return lines;
}
