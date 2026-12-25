// SPDX-License-Identifier: MIT
// The two directions in which an area can be straight one way, for One Way in the column: along the ship and across it. Which of an area's sides run which way, the one
// direction that says it for all picked areas at once, which way they are now, and the lines that show it on them while a button is pointed at. By the places on the
// screen alone: what an area becomes is the core's (rust/src/build/body/ways.rs).
//
// - **Along** is the pair of sides that runs more fore and aft than to the sides; **across** the other one. On an area that faces fore or aft neither pair runs along the
//   ship: there along is up and down.
// - **An area with more than four lines round it** has four sides where four of its corners are plainly sharper than the rest, as one has beside a line that ends on it.
//   Any other has its two directions from its lines one by one, and no straight pair to be told.
import type * as api from '@drydock-soh/core/api';
import type { Topology } from '../../../shared/packed-topology';
import { edgesOfFace, onePerFace } from '../edit-selection';

export const WAYS = ['along', 'across'] as const;
export type Way = (typeof WAYS)[number];
/** A straight piece to be drawn, from one place to the other. */
export type Piece = readonly [api.Vec3, api.Vec3];

/** Where along the other two sides the lines of a direction are drawn. */
const SHOWN_AT = [0.25, 0.5, 0.75] as const;
/** Lines of one side turn by no more than this where they meet. */
const RUNS_ON_DEG = 45;
/** A line is bent when a place on it is off its chord by more than this share of the chord. */
const BENT = 1e-4;
/** How many directions are tried for one that suits areas facing many ways. */
const TRIED = 64;

const sub = (a: api.Vec3, b: api.Vec3): api.Vec3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const dot = (a: api.Vec3, b: api.Vec3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const plus = (a: api.Vec3, b: api.Vec3, k = 1): api.Vec3 => [a[0] + k * b[0], a[1] + k * b[1], a[2] + k * b[2]];
const size = (a: api.Vec3): number => Math.hypot(a[0], a[1], a[2]);
const unit = (a: api.Vec3): api.Vec3 => {
  const l = size(a);
  return l > 0 ? [a[0] / l, a[1] / l, a[2] / l] : [0, 0, 0];
};
/** How much more a direction runs fore and aft than to the sides. */
const foreAft = (d: api.Vec3): number => Math.abs(d[1]) - Math.abs(d[0]);

/** An area, with the directions that its sides run in. */
export interface Sided {
  readonly along: api.Vec3;
  readonly across: api.Vec3;
  /** Its four sides one after another, each as the places it is drawn through; none where it hasn't four. */
  readonly sides: readonly (readonly api.Vec3[])[] | null;
  /** Whether the first and the third of them run along. */
  readonly firstAlong: boolean;
  readonly middle: api.Vec3;
  /** How far it reaches from there. */
  readonly reach: number;
}

/** The lines round face `f` one after another, each as the places it is drawn through; null for a face with a hole or a slit. */
function outline(t: Topology, f: number): (readonly api.Vec3[])[] | null {
  const left = new Set(edgesOfFace(t, f));
  const at = new Map<number, number[]>();
  for (const e of left) for (const p of t.edges[e]!) at.set(p, [...(at.get(p) ?? []), e]);
  if (left.size < 3 || [...at.values()].some((l) => l.length !== 2)) return null;
  const out: (readonly api.Vec3[])[] = [];
  let edge = [...left][0]!;
  let from = t.edges[edge]![0];
  while (left.delete(edge)) {
    const [a, b] = t.edges[edge]!;
    const places = t.curves?.[edge] ?? [t.points[a]!, t.points[b]!];
    out.push(a === from ? places : [...places].reverse());
    from = a === from ? b : a;
    const was = edge;
    edge = at.get(from)!.find((e) => e !== was)!;
  }
  return left.size ? null : out;
}

const chord = (side: readonly api.Vec3[]): api.Vec3 => sub(side.at(-1)!, side[0]!);

/** The lines of an outline joined into its sides: into four where four corners stand out, else each line is one. */
function sidesOf(lines: readonly (readonly api.Vec3[])[]): readonly (readonly api.Vec3[])[] {
  if (lines.length <= 4) return lines;
  const turn = lines.map((l, i) => {
    const [a, b] = [unit(chord(lines.at(i - 1)!)), unit(chord(l))];
    return (Math.acos(Math.min(1, Math.max(-1, dot(a, b)))) * 180) / Math.PI;
  });
  const sharpest = turn.map((_, i) => i).sort((a, b) => turn[b]! - turn[a]!);
  const next = turn[sharpest[4]!]!;
  if (next > RUNS_ON_DEG || turn[sharpest[3]!]! < next + 5) return lines;
  const starts = sharpest.slice(0, 4).sort((a, b) => a - b);
  return starts.map((s, k) => {
    const count = (starts[(k + 1) % 4]! - s + lines.length) % lines.length;
    return Array.from({ length: count }, (_, i) => lines[(s + i) % lines.length]!).flatMap((l, i) => (i ? l.slice(1) : l));
  });
}

function sided(t: Topology, f: number): Sided | null {
  const lines = outline(t, f);
  if (!lines) return null;
  const corners = lines.map((l) => l[0]!);
  const middle = corners.reduce((s, p) => plus(s, p, 1 / corners.length), [0, 0, 0] as api.Vec3);
  const reach = Math.max(...corners.map((p) => size(sub(p, middle))));
  const sides = sidesOf(lines);
  const ways = sides.map(chord);
  if (sides.length === 4) {
    // Opposite sides go round the area in opposite directions.
    const [first, second] = [unit(sub(ways[0]!, ways[2]!)), unit(sub(ways[1]!, ways[3]!))];
    const firstAlong = foreAft(first) >= foreAft(second);
    return { along: firstAlong ? first : second, across: firstAlong ? second : first, sides, firstAlong, middle, reach };
  }
  const units = ways.map(unit);
  const along = units.reduce((a, b) => (foreAft(b) > foreAft(a) ? b : a));
  const across = units.reduce((a, b) => (Math.abs(dot(b, along)) < Math.abs(dot(a, along)) ? b : a));
  return { along, across, sides: null, firstAlong: true, middle, reach };
}

/** The faces `picked` of `t`, each once, with their directions. Those without an outline that goes round once are left out. */
export const sidedAreas = (t: Topology, picked: readonly number[]): Sided[] => onePerFace(t, picked).flatMap((f) => sided(t, f) ?? []);

/** The two sides that a direction runs along, and the two that it runs between, these both the same way round. */
function parted(a: Sided, way: Way): { readonly run: readonly (readonly api.Vec3[])[]; readonly between: readonly [readonly api.Vec3[], readonly api.Vec3[]] } | null {
  if (!a.sides) return null;
  const [p, q, r, s] = a.sides as readonly [readonly api.Vec3[], readonly api.Vec3[], readonly api.Vec3[], readonly api.Vec3[]];
  return (way === 'along') === a.firstAlong ? { run: [p, r], between: [[...s].reverse(), q] } : { run: [q, s], between: [p, [...r].reverse()] };
}

function bent(side: readonly api.Vec3[]): boolean {
  const way = unit(chord(side)), most = BENT * size(chord(side));
  return side.some((p) => {
    const off = sub(p, side[0]!);
    return size(plus(off, way, -dot(off, way))) > most;
  });
}

/** Which way areas that are bent one way are straight now; null where they differ, or where it can't be told. */
export function wayNow(areas: readonly Sided[]): Way | null {
  const of = (a: Sided): Way | null => WAYS.find((w) => {
    const x = parted(a, w);
    return x !== null && !x.run.some(bent) && x.between.some(bent);
  }) ?? null;
  const first = areas[0] ? of(areas[0]) : null;
  return first && areas.every((a) => of(a) === first) ? first : null;
}

/**
 * The one direction, in the ship, that is nearer to `way` than to the other way in each of `areas`: areas round a hull that are straight across it face many ways, and the
 * edit takes one direction for all. The best there is where none suits them all; null without areas.
 */
export function directionFor(areas: readonly Sided[], way: Way): api.Vec3 | null {
  const first = areas[0]?.[way];
  if (!first) return null;
  const other: Way = way === 'along' ? 'across' : 'along';
  const mean = unit(areas.reduce((s, a) => plus(s, a[way], dot(a[way], first) < 0 ? -1 : 1), [0, 0, 0] as api.Vec3));
  const spread = Array.from({ length: TRIED }, (_, i): api.Vec3 => {
    // Evenly over half a ball: a turn of the golden angle for each step up.
    const up = (i + 0.5) / TRIED, out = Math.sqrt(1 - up * up), turn = i * Math.PI * (3 - Math.sqrt(5));
    return [out * Math.cos(turn), out * Math.sin(turn), up];
  });
  let best = mean, most = -Infinity;
  for (const v of [mean, ...spread]) {
    let worst = Infinity;
    for (const a of areas) worst = Math.min(worst, Math.abs(dot(v, a[way])) - Math.abs(dot(v, a[other])));
    if (worst > most + 1e-9) [best, most] = [v, worst];
  }
  return best;
}

/** The place at share `t` of the length of a line drawn through `side`. */
function placeOn(side: readonly api.Vec3[], t: number): api.Vec3 {
  const steps = side.slice(1).map((p, i) => size(sub(p, side[i]!)));
  let left = t * steps.reduce((s, x) => s + x, 0);
  for (const [i, step] of steps.entries()) {
    if (left <= step && step > 0) return plus(side[i]!, sub(side[i + 1]!, side[i]!), left / step);
    left -= step;
  }
  return side.at(-1)!;
}

/** What shows on `areas` that they would be straight this way: three lines over each, or one through the middle of one without four sides. */
export function wayLines(areas: readonly Sided[], way: Way): Piece[] {
  return areas.flatMap((a): Piece[] => {
    const x = parted(a, way);
    if (x) return SHOWN_AT.map((t): Piece => [placeOn(x.between[0], t), placeOn(x.between[1], t)]);
    return [[plus(a.middle, a[way], -0.7 * a.reach), plus(a.middle, a[way], 0.7 * a.reach)]];
  });
}
