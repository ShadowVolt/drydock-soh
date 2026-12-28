// SPDX-License-Identifier: MIT
// A hollow cut out of one part that another part fills again: a bay hollowed out of a hull, and the armor belt that ran
// through the hull there and now stands in the bay. The hull alone looks right, the cut's own answer is, and no check is wrong.
//
// What belongs in a hollow is told apart by how it goes on past the walls. A turret in its well, gear in its bay, a door in its
// frame and a beam's ends stop at the walls or a little way in them, or come in from one side. A part that was there
// before the cut goes on deep into the solid on both sides, across the hollow. So a place in the hollow counts when the part holds it
// and, along one of the ship's axes, the walls both ways too and a tenth of the hollow's size past them. Told from
// `LEAST_SHARE` of the hollow on: a deck, a beam or a rib across a bay takes less.
//
// Tried on 34 designs with 234 such cuts: it found the two hangars that were known to be filled and two gun bores with the gun's
// housing in their far end, and nothing else. By the share alone, without the walls, every turret in its well was named.
import { applyPoint, cutShape, cutsOf, drawingOf, facesOf, PART_TYPES, sampleSurface, shapeFaces, type Edit, type Face, type Mat4, type ShapeName, type Vec3 } from '@drydock-soh/core/api';
import { partText, placeText } from './part-words';
import { questions, type Pair } from './questions';

interface Box {
  readonly min: Vec3;
  readonly max: Vec3;
}
/** A cut's hollow: the part, and the box round what it was cut with, as far as the part reaches. */
interface Hollow {
  readonly part: number;
  readonly box: Box;
}
export interface Filled extends Hollow {
  /** The parts in it, the most first, each with its share of the hollow. */
  readonly by: readonly { readonly part: number; readonly share: number }[];
}

/** A hollow narrower than this is a recess or a port, not room for anything. */
const LEAST_FT = 8;
/** The share of a hollow that the parts running through it take, from which it is told, and the least that one of them is named for. */
const LEAST_SHARE = 0.3, NAMED_SHARE = 0.05;
/** How far past both walls the part has to go on: this share of the hollow's size that way, and at least so many feet. */
const PAST = 0.1, PAST_FT = 2;
/** Places looked at along each side of the box, and the least of them in the hollow for its shares to say something. */
const ALONG = 8, LEAST_PLACES = 20;
/** The most hollows looked at after a step, the largest first, and how long the check looks. */
const AFTER_STEP = 8, CHECK_MS = 1500;

const WAYS: readonly Vec3[] = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]];
const AXES = [0, 1, 2] as const;
const MODES: readonly unknown[] = ['subtract', 'pocket', 'hole'];

const sizeOf = (b: Box): Vec3 => AXES.map((k) => b.max[k] - b.min[k]) as unknown as Vec3;
const volume = (b: Box): number => sizeOf(b).reduce((n, x) => n * Math.max(x, 0), 1);
const meet = (a: Box, b: Box): Box => ({ min: AXES.map((k) => Math.max(a.min[k], b.min[k])) as unknown as Vec3, max: AXES.map((k) => Math.min(a.max[k], b.max[k])) as unknown as Vec3 });

/** The box round every point in a shape's data; null for none. */
function boxRound(v: unknown): Box | null {
  const lo = [Infinity, Infinity, Infinity], hi = [-Infinity, -Infinity, -Infinity];
  const walk = (x: unknown): void => {
    if (x === null || typeof x !== 'object' || x instanceof Uint8Array) return;
    if (Array.isArray(x) && x.length === 3 && x.every((n) => typeof n === 'number')) {
      for (const k of AXES) {
        lo[k] = Math.min(lo[k]!, x[k] as number);
        hi[k] = Math.max(hi[k]!, x[k] as number);
      }
      return;
    }
    for (const y of Object.values(x)) walk(y);
  };
  walk(v);
  return lo[0]! <= hi[0]! ? { min: lo as unknown as Vec3, max: hi as unknown as Vec3 } : null;
}

/** For each place, what is first met each of the six ways: how far off it is, and whether it is met from inside. */
type Seen = readonly ({ readonly ft: number; readonly out: boolean } | null)[];
function look(on: Pair, part: number, places: readonly Vec3[]): Seen[] {
  const hits = sampleSurface(on.design, part, places.flatMap((origin) => WAYS.map((dir) => ({ origin, dir }))));
  return places.map((_, i) => WAYS.map((dir, k) => {
    const h = hits[i * WAYS.length + k];
    return h ? { ft: h.distance, out: h.normal[0] * dir[0] + h.normal[1] * dir[1] + h.normal[2] * dir[2] > 0 } : null;
  }));
}

/** What fills a hollow; null for nothing worth telling. `solids`: the Hull and Mesh parts, each with the box round it. */
function filled(on: Pair, h: Hollow, solids: ReadonlyMap<number, Box>): Filled | null {
  const size = sizeOf(h.box);
  const places: Vec3[] = [];
  // Off the middle of each cell, so that no ray runs along an edge or a seam of a part that is even about its middle.
  for (let i = 0; i < ALONG; i++) for (let j = 0; j < ALONG; j++) for (let k = 0; k < ALONG; k++) {
    places.push([h.box.min[0] + (size[0] * (i + 0.43)) / ALONG, h.box.min[1] + (size[1] * (j + 0.47)) / ALONG, h.box.min[2] + (size[2] * (k + 0.53)) / ALONG]);
  }
  // In the hollow: not in the part, and its walls at least four of the six ways.
  const walls = look(on, h.part, places);
  const hollow = walls.flatMap((w, i) => (w.filter(Boolean).length >= 4 && !w.some((x) => x?.out) ? [i] : []));
  if (hollow.length < LEAST_PLACES) return null;
  const by: { part: number; share: number }[] = [];
  for (const [part, box] of solids) {
    if (part === h.part || volume(meet(box, h.box)) < NAMED_SHARE * volume(h.box)) continue;
    const seen = look(on, part, hollow.map((i) => places[i]!));
    const through = hollow.filter((i, n) => {
      const s = seen[n]!;
      if (s.filter((x) => x?.out).length < 4) return false;
      return AXES.some((a) => [2 * a, 2 * a + 1].every((k) => {
        const wall = walls[i]![k], end = s[k];
        return !!wall && !!end && end.ft >= wall.ft + Math.max(PAST_FT, PAST * size[a]);
      }));
    }).length;
    if (through >= NAMED_SHARE * hollow.length) by.push({ part, share: through / hollow.length });
  }
  by.sort((a, b) => b.share - a.share);
  return by.reduce((n, x) => n + x.share, 0) >= LEAST_SHARE ? { ...h, by } : null;
}

/** The hollows of `list` that hold something, looked at from the largest on until `most` are or `ms` is over; `left` were not. */
function lookAt(on: Pair, list: readonly Hollow[], most: number, ms: number): { readonly found: Filled[]; readonly left: number } {
  const until = performance.now() + ms;
  const solids = new Map<number, Box>();
  const t = questions.partTable(on.design);
  const boxOf = (id: number): Box | null => questions.shape(on.design, id).box;
  const wide = list
    .flatMap((h) => {
      const own = boxOf(h.part);
      return own ? [{ part: h.part, box: meet(h.box, own) }] : [];
    })
    .filter((h) => Math.min(...sizeOf(h.box)) >= LEAST_FT)
    .sort((a, b) => volume(b.box) - volume(a.box));
  if (!wide.length) return { found: [], left: 0 };
  Array.from(t.id).forEach((id, i) => {
    if (t.type[i] !== PART_TYPES.Hull && t.type[i] !== PART_TYPES.Mesh) return;
    const box = boxOf(id);
    if (box) solids.set(id, box);
  });
  const found: Filled[] = [];
  let n = 0;
  for (; n < Math.min(wide.length, most) && performance.now() < until; n++) {
    const f = filled(on, wide[n]!, solids);
    // Cuts one after the other in the same place are one hollow.
    if (f && !found.some((x) => x.part === f.part && volume(meet(x.box, f.box)) > 0.5 * volume(f.box))) found.push(f);
  }
  return { found, left: wide.length - n };
}

const corners = (faces: readonly Face[]): Vec3[] => faces.flatMap((f) => f.tris.flatMap((x) => x.map((c) => c.pos)));

/** The corners of what a cut is made with, as an edit gives it; null for a profile, which has none until it is made, and for a part that isn't there. */
function cutterCorners(on: Pair, cutter: unknown): Vec3[] | null {
  const c = cutter as { shapes?: { shape: ShapeName; args: unknown[] }[]; faces?: readonly Face[]; part?: number } | null;
  if (Array.isArray(c?.shapes)) return c.shapes.flatMap((s) => corners(shapeFaces(s.shape, s.args)));
  if (Array.isArray(c?.faces)) return corners(c.faces);
  if (typeof c?.part === 'number' && questions.part(on.design, c.part)) return corners(facesOf(on.design, c.part));
  return null;
}

/** The corners a part has now and had not before. */
function cornersLeft(before: Pair, now: Pair, part: number): Vec3[] {
  const key = (p: Vec3): string => p.map((x) => Math.round(x * 100) + 0).join();
  const had = new Set(questions.part(before.design, part) ? corners(facesOf(before.design, part)).map(key) : []);
  return corners(facesOf(now.design, part)).filter((p) => !had.has(key(p)));
}

/** The hollows that a part keeps a record of. */
function kept(on: Pair, part: number, only?: (step: number) => boolean): Hollow[] {
  return cutsOf(on.design, on.companion, part).flatMap((c) => {
    if (c.op !== 'cutPart' || !c.fits || !MODES.includes(c.mode) || (only && !only(c.step))) return [];
    const box = boxRound(cutShape(on.companion, part, c.step) ?? plainCutter(on, part, c.step));
    return box ? [{ part, box }] : [];
  });
}
/** The corners of a cutter that a body keeps as plain faces, in the body's own frame. */
function plainCutter(on: Pair, part: number, step: number): Vec3[] | null {
  const drawing = drawingOf(on.companion, part)?.drawing as { frame?: Mat4; steps?: readonly { id: number; args: readonly unknown[] }[] } | undefined;
  const own = cutterCorners(on, drawing?.steps?.find((s) => s.id === step)?.args[1]);
  return own && drawing?.frame ? own.map((p) => applyPoint(drawing.frame!, p)) : own;
}

const words = (on: Pair, f: Filled): string => {
  const names = on.companion.names;
  const [first, ...more] = f.by.slice(0, 3);
  const pct = (x: number): string => `${Math.round(100 * x)}%`;
  const size = sizeOf(f.box).map((x) => String(Math.round(x))).join(' x ');
  const middle = AXES.map((k) => (f.box.min[k] + f.box.max[k]) / 2) as unknown as Vec3;
  const rest = more.length ? `, and ${more.map((x) => `${partText(names, x.part)} ${pct(x.share)}`).join(', ')}` : '';
  return `The hollow cut out of ${partText(names, f.part)} at ${placeText(middle)}, ${size} ft, isn't empty: ${partText(names, first!.part)} runs through it and takes ${pct(first!.share)} of it${rest}. see_section shows it. If it isn't meant to be there, cut it too.`;
};

/** After a step: a line for each hollow that its cuts made and another part fills. `edits` are the step's. '' for none, each line after a line break. It never throws: the step stands. */
export function filledLines(before: Pair, now: Pair, edits: readonly Edit[]): string {
  try {
    const list: Hollow[] = [];
    const cut = new Map<number, unknown[]>();
    for (const e of edits) {
      const [part, second, third] = (Array.isArray(e?.args) ? e.args : []) as [number, unknown, { mode?: unknown } | undefined];
      if (typeof part !== 'number' || !questions.part(now.design, part)) continue;
      if (e.op === 'setCutter') list.push(...kept(now, part, (step) => step === second));
      if (e.op === 'cutPart' && MODES.includes(third?.mode)) cut.set(part, [...(cut.get(part) ?? []), second]);
    }
    for (const [part, cutters] of cut) {
      const had = new Set(questions.part(before.design, part) ? cutsOf(before.design, before.companion, part).map((c) => c.step) : []);
      const own = kept(now, part, (step) => !had.has(step));
      // A part that keeps no record: from the cutters themselves. One may be a part made and gone within the step, or a profile: a cut by itself is then told by the corners it left.
      list.push(...(own.length ? own : cutters.flatMap((c) => {
        const box = boxRound(cutterCorners(now, c) ?? cutterCorners(before, c) ?? (cutters.length === 1 ? cornersLeft(before, now, part) : null));
        return box ? [{ part, box }] : [];
      })));
    }
    return lookAt(now, list, AFTER_STEP, CHECK_MS).found.map((f) => `\n${words(now, f)}`).join('');
  } catch {
    return '';
  }
}

/** What was found on a ship, kept while it is the same one: looking takes long on a large ship. */
const shipFound = new WeakMap<Pair['design'], { readonly companion: Pair['companion']; readonly lines: string[] }>();

/** The same for the whole ship, for `check`: every cut that a part keeps a record of. */
export function shipFilledLines(on: Pair): string[] {
  const was = shipFound.get(on.design);
  if (was?.companion === on.companion) return was.lines;
  try {
    const t = questions.partTable(on.design);
    const hulls = Array.from(t.id).filter((_, i) => t.type[i] === PART_TYPES.Hull);
    const { found, left } = lookAt(on, hulls.flatMap((id) => kept(on, id)), Infinity, CHECK_MS);
    const lines = [...found.map((f) => words(on, f)), ...(left ? [`${left} smaller cut${left === 1 ? " wasn't" : "s weren't"} looked at for parts that fill them, as it would take too long.`] : [])];
    shipFound.set(on.design, { companion: on.companion, lines });
    return lines;
  } catch {
    return [];
  }
}
