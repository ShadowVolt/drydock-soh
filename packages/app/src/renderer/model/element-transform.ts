// SPDX-License-Identifier: MIT
// G, R and S on the picked points, edges or faces of the part in edit mode, and the edits Merge and Dissolve make.
// While a session runs, ElementPreview works out where the picked points go from the part's welded view alone: no core
// edit runs per pointer move, however big the part. Confirming makes one core edit (moveElements, with uv: 'correct'
// when the header's Correct UVs is on), wrapped for live symmetry by core's own rule. MoveMemory lets the pick follow
// the points through the move, its undo and its redo.
//
// Prior art: Blender's edit-mode Grab, Rotate and Resize (the same modal as object mode, the pivot at the selection's
// median point), its Mirror modifier's Clipping and On Cage (a point on the mirror plane stays on it, and the far half
// follows the kept half, in the preview as at confirm), Merge (M) and Dissolve (X, Delete), and Correct Face Attributes
// in the transform options. Pitfalls met here: running core on every frame (the preview is plain arithmetic on the
// welded points); a seam that lifts on screen and drops at confirm (the preview clips as core clips, within SNAP_FT);
// a pick lost after the move (carried through where each picked point went, not through an inverse, which a flatten
// doesn't have).
import * as api from '@drydock-soh/core/api';
import { inCellOrder, type PickSnapshot } from './edit-selection';
import type { Welded } from '../../shared/packed-topology';

/** Where matrix `m` (row-major, affine) puts point `p`: plain arithmetic, no call into core. */
function transformed(m: api.Mat4, x: number, y: number, z: number): [number, number, number] {
  return [
    m[0]! * x + m[1]! * y + m[2]! * z + m[3]!,
    m[4]! * x + m[5]! * y + m[6]! * z + m[7]!,
    m[8]! * x + m[9]! * y + m[10]! * z + m[11]!,
  ];
}

/** Where a session puts each point: by its welded number and its place now; null for one that stays. */
export type Way = (point: number, p: api.Vec3) => readonly [number, number, number] | null;
/** Every point by matrix `m`. */
export const wayOf = (m: api.Mat4): Way => (_, p) => transformed(m, p[0], p[1], p[2]);
/** Each group's points by its own matrix (Individual Origins); a point in none stays. */
export function islandWay(groups: readonly { points: readonly number[]; m: api.Mat4 }[]): Way {
  const by = new Map<number, api.Mat4>();
  for (const g of groups) for (const i of g.points) by.set(i, g.m);
  return (i, p) => {
    const m = by.get(i);
    return m ? transformed(m, p[0], p[1], p[2]) : null;
  };
}

const AXIS: Readonly<Record<'x' | 'y' | 'z', 0 | 1 | 2>> = { x: 0, y: 1, z: 2 };

/**
 * The walk path or ladder open in edit mode: its two ends, its welded view, and where an end let go at a place joins another
 * path's end (null: nowhere near one). Edit mode sets it, and the preview and the edit both go by it, so an end lands
 * exactly where it was drawn, on the joint's own numbers.
 */
export interface OpenPath {
  readonly part: number;
  readonly t: Welded;
  readonly ends: readonly [api.Vec3, api.Vec3];
  joint(p: api.Vec3): api.Vec3 | null;
}
let openPath: OpenPath | null = null;
export function setOpenPath(p: OpenPath | null): void {
  openPath = p;
}
/** Where a path's end goes: `q`, or the joint it is at when it is moved alone. A whole path that is moved keeps its length. */
const atJoint = (q: [number, number, number], alone: boolean, path: OpenPath): [number, number, number] => (alone ? ([...(path.joint(q) ?? q)] as [number, number, number]) : q);

/** core's mirrorPoint, here because a preview asks for thousands of points at every move of the pointer. */
function mirrored(p: readonly [number, number, number], s: api.MirrorPlane): [number, number, number] {
  const q: [number, number, number] = [p[0], p[1], p[2]];
  q[AXIS[s.axis]] = 2 * s.at - q[AXIS[s.axis]];
  return q;
}
/** core's sideOfPlane, for the same reason: 1 the kept half, -1 the far half, 0 the seam. */
function sideOf(p: api.Vec3, s: api.MirrorPlane): 1 | -1 | 0 {
  const d = (p[AXIS[s.axis]] - s.at) * (s.keep === 'positive' ? 1 : -1);
  return d > api.SNAP_FT ? 1 : d < -api.SNAP_FT ? -1 : 0;
}
/** Each view's points by place, for their mirror partners: a proportional move asks again at every change of its reach. */
const byPlace = new WeakMap<Welded, api.PointLookup<number>>();
function placesOf(t: Welded): api.PointLookup<number> {
  let look = byPlace.get(t);
  if (!look) byPlace.set(t, (look = new api.PointLookup(t.points.map((at, i) => ({ at, value: i })), api.SNAP_FT)));
  return look;
}

/** Built from the topology alone: it holds no host and imports no edit function, so it can't run core. */
export class ElementPreview {
  private readonly ids: Int32Array;
  /** For each picked point (by its place in `ids`), the clip planes it sits on: [axis, at] pairs. */
  private readonly held: (readonly (readonly [0 | 1 | 2, number])[])[];
  private readonly out: Float32Array;

  /** With a mirror: for each picked point (by its place in `ids`), its partner on the far half, or -1 (none, or on the seam). */
  private readonly partners: Int32Array;
  /** With a mirror: for each picked point, the place in `ids` of the kept point it is the partner of, or -1. */
  private readonly mirrorOf: Int32Array;

  /**
   * `mirror`, the part's live symmetry plane when it has one: each picked point on the kept half then also moves its
   * partner on the far half (the point at its mirror, within SNAP_FT) to the mirror of where it goes, as Blender's Mirror
   * modifier shows both halves while dragging. Seam points are clipped and have no partner. A picked partner goes to the
   * mirror too, not where `m` alone would put it, since confirm rebuilds the far half from the kept half.
   */
  constructor(
    private readonly t: Welded,
    points: readonly number[] /* EditSelection.pointIndices() */,
    clip: readonly api.SymmetrySpec[],
    private readonly mirror?: api.MirrorPlane,
  ) {
    this.ids = Int32Array.from(points);
    const planes = clip.map((s) => [AXIS[s.axis ?? 'x'], s.at ?? 0] as const);
    // As core's moveElements: a point within SNAP_FT of a clip plane keeps its coordinate across it.
    this.held = points.map((i) => planes.filter(([k, at]) => Math.abs(t.points[i]![k]! - at) <= api.SNAP_FT));
    this.out = new Float32Array(3 * t.points.length);
    t.points.forEach((p, i) => this.out.set(p, 3 * i));
    this.partners = new Int32Array(points.length).fill(-1);
    this.mirrorOf = new Int32Array(points.length).fill(-1);
    if (mirror) {
      const kept = points.flatMap((i, k) => (sideOf(t.points[i]!, mirror) === 1 ? [k] : []));
      if (kept.length) {
        const look = placesOf(t);
        for (const k of kept) {
          const j = look.near(mirrored(t.points[points[k]!]!, mirror));
          // One on the kept half or the seam is no mirror. A partner that is picked itself (a face across the plane)
          // still goes to the mirror, as confirm rebuilds the far half from the kept half.
          if (j !== undefined && sideOf(t.points[j]!, mirror) === -1) this.partners[k] = j;
        }
      }
      // For each picked point that is a kept point's partner, that kept point's place in `ids`.
      const at = new Map(points.map((i, k) => [i, k]));
      this.partners.forEach((j, k) => {
        const q = j >= 0 ? at.get(j) : undefined;
        if (q !== undefined) this.mirrorOf[q] = k;
      });
    }
  }

  /** Every point this preview moves: the picked ones and, with a mirror, their partners. */
  movedPoints(): number[] {
    return [...new Set([...this.ids, ...this.partners.filter((j) => j >= 0)])];
  }

  /** Mirror partners on the far half not already in the pick, so moveElements moves both sides before withSymmetry slices straddling faces. */
  partnerPoints(): api.Vec3[] {
    if (!this.mirror) return [];
    const picked = new Set(this.ids);
    const seen = new Set<number>();
    const out: api.Vec3[] = [];
    for (let k = 0; k < this.partners.length; k++) {
      const j = this.partners[k]!;
      if (j >= 0 && !picked.has(j) && !seen.has(j)) {
        seen.add(j);
        out.push([...this.t.points[j]!] as api.Vec3);
      }
    }
    return out;
  }

  /** Where the k-th picked point goes by `way` (null: nowhere): the mirror of its kept point's move when it is one's partner. */
  private moved(k: number, way: Way): [number, number, number] | null {
    const o = this.mirrorOf[k]!;
    if (o < 0) return this.own(k, way);
    const q = this.own(o, way);
    return q && mirrored(q, this.mirror!);
  }

  /** Where `way` itself puts the k-th picked point, held on its clip planes, before any mirror. */
  private own(k: number, way: Way): [number, number, number] | null {
    const i = this.ids[k]!;
    const to = way(i, this.t.points[i]!);
    if (!to) return null;
    const q: [number, number, number] = [to[0], to[1], to[2]];
    for (const [axis, at] of this.held[k]!) q[axis] = at;
    return openPath?.t === this.t ? atJoint(q, this.ids.length === 1, openPath) : q;
  }

  /**
   * The part's welded positions with the picked points moved by m (clipped points kept on their planes) and, with a
   * mirror, their partners moved to match, as a flat xyz array: no core edit runs. The same array comes back each call, updated; copy it to keep it.
   */
  positions(m: api.Mat4): Float32Array {
    return this.positionsTo(wayOf(m));
  }

  /**
   * As positions, with each group's points moved by its own matrix (Individual Origins: an island of faces about its own
   * center); a picked point in no group stays where it is. A partner on the far half follows its kept point's group.
   */
  positionsBy(groups: readonly { points: readonly number[]; m: api.Mat4 }[]): Float32Array {
    return this.positionsTo(islandWay(groups));
  }

  /** Each picked point in a group, before and after its group's matrix: every island's moves, joined, for MoveMemory. */
  movesBy(groups: readonly { points: readonly number[]; m: api.Mat4 }[]): { from: api.Vec3; to: api.Vec3 }[] {
    return this.movesTo(islandWay(groups));
  }

  /** The welded positions with each picked point where `way` puts it (null: where it is), partners to match. */
  positionsTo(way: Way): Float32Array {
    for (let k = 0; k < this.ids.length; k++) {
      const i = this.ids[k]!;
      const q = this.moved(k, way);
      this.out.set(q ?? this.t.points[i]!, 3 * i);
      const j = this.partners[k]!;
      if (j >= 0) this.out.set(q ? mirrored(q, this.mirror!) : this.t.points[j]!, 3 * j);
    }
    return this.out;
  }

  /**
   * How many points the last positions() moved on each side of x = 0, each once, seam points left out: the smoke test
   * reads it. Only the picked points and their partners are looked at, so it costs no more than the preview.
   */
  movedSides(): { plusX: number; minusX: number } {
    const n = { plusX: 0, minusX: 0 };
    const seen = new Set<number>();
    const count = (i: number): void => {
      const q = this.t.points[i]!;
      if (q[0] === 0 || seen.has(i)) return;
      seen.add(i);
      const o = this.out;
      if (o[3 * i] !== Math.fround(q[0]) || o[3 * i + 1] !== Math.fround(q[1]) || o[3 * i + 2] !== Math.fround(q[2])) n[q[0] > 0 ? 'plusX' : 'minusX']++;
    };
    this.ids.forEach((i, k) => {
      count(i);
      if (this.partners[k]! >= 0) count(this.partners[k]!);
    });
    return n;
  }

  /** Each picked point's place before and after `m`, in full precision: what MoveMemory carries the pick by. */
  moves(m: api.Mat4): { from: api.Vec3; to: api.Vec3 }[] {
    return this.movesTo(wayOf(m));
  }

  /** The same by `way`, without the points that stay. */
  movesTo(way: Way): { from: api.Vec3; to: api.Vec3 }[] {
    return Array.from(this.ids).flatMap((i, k) => {
      const to = this.moved(k, way);
      return to ? [{ from: [...this.t.points[i]!] as unknown as api.Vec3, to }] : [];
    });
  }
}

/**
 * A lookup of points by place, within api.FUZZ on every axis, as core welds them. Of several that close, the first in
 * the order of a grid of 4 FUZZ cells, as the lookup this replaced scanned them.
 */
function placeMap(pairs: readonly { key: api.Vec3; value: api.Vec3 }[]): (p: api.Vec3) => api.Vec3 | undefined {
  const entries = inCellOrder(pairs.map((e) => ({ at: e.key, value: e.value })), 4 * api.FUZZ);
  const look = new api.PointLookup(entries, api.FUZZ, { first: true });
  return (p) => look.near(p);
}

/** A confirmed move: where each picked point went, both ways, and the worker's marks before and after its step. */
interface MoveRecord {
  forward: (p: api.Vec3) => api.Vec3;
  back: (p: api.Vec3) => api.Vec3;
  /** The pick from before the step, by position, which its undo takes again (a merge's). */
  pickBefore?: PickSnapshot;
  before: string;
  after: string | null;
}

/** How many confirmed moves are kept for their undo and redo. */
const MOVES_KEPT = 64;

/**
 * The confirmed element moves of one edit-mode visit, so the pick can follow its points (EditSelection.carryTo's
 * `moved`): after the move's own step, after its undo and after its redo. The steps are told apart by the worker's
 * marks (DocumentHost.mark), which are equal only for the same design, so an undo brings back the mark from before the
 * move. Where each picked point went is kept from the preview, so a flatten (no inverse) and a clipped point (snapped
 * back onto its plane) are carried exactly. Only those points are mapped: any other point of the pick at the time of the
 * step (one picked after the move) stays where it is.
 */
export class MoveMemory {
  private readonly records: MoveRecord[] = [];

  /**
   * A move was confirmed from the state marked `before`; `moves` are where its picked points go (every point the pick
   * used, from ElementPreview.moves, or mergeMoves for a merge). `oneWay`: the undo carries nothing back by the points,
   * for a merge, whose one merged point can't say which of its points the pick held. `pickBefore`: the pick before the
   * step (EditSelection.snapshot), which its undo brings back whole, as Blender does on the undo of a merge.
   */
  expect(moves: readonly { from: api.Vec3; to: api.Vec3 }[], before: string, o: { oneWay?: boolean; pickBefore?: PickSnapshot } = {}): void {
    const fwd = placeMap(moves.map((x) => ({ key: x.from, value: x.to })));
    const bwd = o.oneWay ? () => undefined : placeMap(moves.map((x) => ({ key: x.to, value: x.from })));
    // A confirmed move that never got a step (refused, or moving nothing) leaves its record waiting: the next of the
    // user's steps from `before` would take it, so a waiting one is dropped first.
    this.drop();
    this.records.push({
      // Only the move's own points are carried: a point picked since the move stays where it is (Blender never moves
      // a later pick through an undo).
      forward: (p) => fwd(p) ?? p,
      back: (p) => bwd(p) ?? p,
      ...(o.pickBefore ? { pickBefore: o.pickBefore } : {}),
      before,
      after: null,
    });
    if (this.records.length > MOVES_KEPT) this.records.shift();
  }

  /** Forgets a confirmed move whose step never came. */
  drop(): void {
    if (this.records.length && this.records[this.records.length - 1]!.after === null) this.records.pop();
  }

  /**
   * A step went from the state marked `prev` to `now`: where the picked points went (`map`), when it was a confirmed
   * move's own step (the user's, from the move's `before`), its undo or its redo; for the undo of one kept with a
   * `pickBefore`, that pick (`restore`); undefined for any other step.
   */
  stepped(prev: string, now: string, by: 'user' | 'claude'): { map: (p: api.Vec3) => api.Vec3 } | { restore: PickSnapshot } | undefined {
    if (prev === now) return undefined;
    const last = this.records[this.records.length - 1];
    if (last && last.after === null) {
      if (by === 'user' && prev === last.before) {
        last.after = now;
        return { map: last.forward };
      }
      this.records.pop();
    }
    if (by !== 'user') return undefined;
    for (let i = this.records.length - 1; i >= 0; i--) {
      const r = this.records[i]!;
      if (prev === r.after && now === r.before) return r.pickBefore ? { restore: r.pickBefore } : { map: r.back };
      if (prev === r.before && now === r.after) return { map: r.forward };
    }
    return undefined;
  }

  /**
   * The state marked `was` took the mark `now` in place, with no step (a save stored the measured hull volume in it, or
   * committed its paint): the moves that began or ended there now begin or end at `now`, so their undo and redo are
   * still told apart.
   */
  renamed(was: string, now: string): void {
    if (was === now) return;
    for (const r of this.records) {
      if (r.before === was) r.before = now;
      if (r.after === was) r.after = now;
    }
  }

  clear(): void {
    this.records.length = 0;
  }
}

/**
 * Where a drag on the pick runs, and what it is mirrored through. A Tweak pressed on the half live symmetry replaces
 * (`far`, with `mirror` the part's plane) runs about the mirror of the pick's median, beside what the user holds, and
 * its move is mirrored back onto the kept half (keptHalfMove), so the element under the cursor follows the pointer.
 * Any other drag, and every drag with no live symmetry, runs about the median with nothing to mirror.
 */
export function tweakSide(pivot: api.Vec3, mirror: api.MirrorPlane | undefined, far: boolean): { pivot: api.Vec3; flip: api.MirrorPlane | null } {
  return far && mirror ? { pivot: api.mirrorPoint(pivot, mirror), flip: mirror } : { pivot, flip: null };
}

/**
 * The move the kept half makes for session matrix `m`: `m` itself, or with `flip` its mirror through that plane (the
 * part across the plane flips sign, and a turn goes the other way). The preview and the confirmed edit both use it.
 */
export function keptHalfMove(m: api.Mat4, flip: api.MirrorPlane | null): api.Mat4 {
  return flip ? api.mirrorMatrix(m, flip) : m;
}

/** The links of the design's parts, as the companion holds them: the linked duplicates an edit on one carries to the rest. */
type Links = api.Companion['links'];

/**
 * The one edit a confirmed element transform makes; `uv` from the header's Correct UVs toggle. Through api.handEdits:
 * live symmetry (`live`) and linked duplicates (`links`) follow it. A path has ends in place of elements (setPathEnds).
 * `falloff`: a proportional move's, which the points round the elements follow.
 */
export function elementEdit(
  part: number,
  elements: api.MeshElements,
  m: api.Mat4,
  live: api.Companion['symmetry'],
  uv: 'keep' | 'correct',
  links: Links = {},
  falloff?: api.Falloff,
  partners?: readonly api.Vec3[],
  state?: number,
): api.Edit[] {
  if (openPath?.part === part) return api.handEdits(pathEdit(openPath, elements, m), { symmetry: live, links });
  const opts = { ...(uv === 'correct' ? { uv } : {}), ...(falloff ? { falloff } : {}), ...(state !== undefined ? { state } : {}) };
  const optArg = Object.keys(opts).length ? opts : undefined;
  const sym = Object.hasOwn(live, String(part)) ? live[String(part)] : undefined;
  const list: api.Edit[] = [api.moveElements(part, elements, m, optArg)];
  if (sym && partners?.length && !falloff) {
    list.push(api.moveElements(part, { points: [...partners] }, api.mirrorMatrix(m, sym), optArg));
  }
  return api.handEdits(list, { symmetry: live, links });
}

/** The one edit a confirmed slide makes. The core keeps the texture in place whatever Correct UVs says. */
export function slideEdit(part: number, elements: api.MeshElements, opts: api.SlideOptions, live: api.Companion['symmetry'], links: Links = {}, state?: number): api.Edit[] {
  const slideOpts = state !== undefined && opts.state === undefined ? { ...opts, state } : opts;
  return api.handEdits([api.slideElements(part, elements, slideOpts)], { symmetry: live, links });
}

/** The open path with the ends `elements` names moved by `m`, each onto a joint it comes to. */
function pathEdit(p: OpenPath, elements: api.MeshElements, m: api.Mat4): api.Edit[] {
  const named = 'points' in elements ? elements.points : 'edges' in elements ? p.ends : [];
  const same = (a: readonly number[], b: readonly number[]): boolean => a.every((x, i) => x === b[i]);
  const picked = p.ends.map((e) => named.some((q) => same(e, q)));
  const alone = picked[0] !== picked[1];
  const ends = p.ends.map((e, i) => (picked[i] ? atJoint(transformed(m, e[0], e[1], e[2]), alone, p) : e)) as unknown as [api.Vec3, api.Vec3];
  return picked.some((x) => x) ? [api.setPathEnds(p.part, ends)] : [];
}

/**
 * Merge's edit on the picked `elements`: mergePoints at the centre, the first, the last or each group's own centre, or
 * mergeByDistance among the picked points only, as Blender's Merge by Distance works on the selection.
 */
export function mergeEdit(
  part: number,
  elements: api.MeshElements,
  choice: 'centre' | 'first' | 'last' | 'collapse' | { distanceFt: number },
  live: api.Companion['symmetry'],
  links: Links = {},
  state?: number,
): api.Edit[] {
  const st = state !== undefined ? { state } : {};
  const e =
    typeof choice !== 'string'
      ? api.mergeByDistance(part, { distanceFt: choice.distanceFt, elements, ...st })
      : api.mergePoints(part, elements, { at: choice, ...st });
  return api.handEdits([e], { symmetry: live, links });
}

/**
 * Where Merge at centre ('centre') or Collapse ('collapse') takes the picked `points` (welded point indices of `t`):
 * all to their centre, or each group joined by the part's edges to its own centre, each point counted once, as core's
 * mergePoints does. Given to MoveMemory.expect, so the merged points stay picked, as Blender keeps them.
 */
export function mergeMoves(t: Welded, points: readonly number[], at: 'centre' | 'collapse'): { from: api.Vec3; to: api.Vec3 }[] {
  const ids = [...new Set(points)];
  const up = new Map(ids.map((i) => [i, i]));
  const root = (i: number): number => {
    let r = i;
    while (up.get(r) !== r) r = up.get(r)!;
    return r;
  };
  if (at === 'collapse') {
    for (const [a, b] of t.edges) if (up.has(a) && up.has(b)) up.set(root(a), root(b));
  } else {
    for (const i of ids) up.set(root(i), root(ids[0]!));
  }
  const groups = new Map<number, number[]>();
  for (const i of ids) {
    const r = root(i);
    const g = groups.get(r);
    if (g) g.push(i);
    else groups.set(r, [i]);
  }
  const out: { from: api.Vec3; to: api.Vec3 }[] = [];
  for (const g of groups.values()) {
    if (g.length < 2) continue;
    const to = [0, 1, 2].map((k) => g.reduce((s, i) => s + t.points[i]![k]!, 0) / g.length) as unknown as api.Vec3;
    for (const i of g) out.push({ from: [...t.points[i]!] as unknown as api.Vec3, to });
  }
  return out;
}

/** Dissolve's edit: what is dissolved follows the elements' form (points, edges or faces). */
export function dissolveEdit(part: number, elements: api.MeshElements, live: api.Companion['symmetry'], links: Links = {}, state?: number): api.Edit[] {
  return api.handEdits([api.dissolve(part, elements, state !== undefined ? { state } : undefined)], { symmetry: live, links });
}

/** Mesh › Shading's four: the kind each reads the pick as, and its edit. */
export const SHADING = {
  'mesh.shadeSmooth': ['faces', (part, e, state) => api.shadeFaces(part, e as api.FaceSelector, { how: 'smooth', ...(state !== undefined ? { state } : {}) })],
  'mesh.shadeFlat': ['faces', (part, e, state) => api.shadeFaces(part, e as api.FaceSelector, { how: 'flat', ...(state !== undefined ? { state } : {}) })],
  'mesh.markSharp': ['edges', (part, e, state) => api.markEdges(part, e, { how: 'sharp', ...(state !== undefined ? { state } : {}) })],
  'mesh.clearSharp': ['edges', (part, e, state) => api.markEdges(part, e, { how: 'smooth', ...(state !== undefined ? { state } : {}) })],
} as const satisfies Record<string, readonly ['faces' | 'edges', (part: number, elements: api.MeshElements, state?: number) => api.Edit]>;
export type ShadingAction = keyof typeof SHADING;

/** The edits of a Shading entry on the elements it reads. */
export function shadingEdit(a: ShadingAction, part: number, elements: api.MeshElements, live: api.Companion['symmetry'], links: Links = {}, state?: number): api.Edit[] {
  return api.handEdits([SHADING[a][1](part, elements, state)], { symmetry: live, links });
}

/** Delete's edit: the faces using the elements go (core's deleteElements), as the elements' form says. */
export function deleteEdit(part: number, elements: api.MeshElements, live: api.Companion['symmetry'], links: Links = {}, state?: number): api.Edit[] {
  return api.handEdits([api.deleteElements(part, elements, state !== undefined ? { state } : undefined)], { symmetry: live, links });
}
