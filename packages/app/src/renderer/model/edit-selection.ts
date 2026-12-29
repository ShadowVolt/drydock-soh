// SPDX-License-Identifier: MIT
// Edit-mode selection for one editable part (list, quad, state, or path), kept apart from the DOM and the renderer: the select mode (points,
// edges or faces), the picked elements in pick order with an active one, Blender's conversions between the modes,
// loops, Select All, None and Invert, Select Similar, and the selector the core edits take. Also the two pickers the
// view calls: the element nearest the pointer and the elements inside a box.
//
// Indices are into the part's welded view (Topology: points, edges, faces; a face index is the stored face's). What
// the user sees as one face may be several stored faces (topology.face gives each one's face: joined faces, or two loose
// triangles that pair), so faces mode always takes all of them together, and only a face's outline counts: its edges, its
// points, and no point inside it. What counts as a loop or as alike is core's (api.edgeLoop, api.faceLoop,
// api.similarFaces); the page only keeps the pick.
//
// Prior art: Blender's select modes. Switching up (points to edges to faces) keeps an element only when all its corners
// (or edges) are picked; switching down gives every corner or edge of what was picked. Shift-click toggles and makes
// the clicked element active. Box select in solid shading takes only visible elements. The click order is kept apart
// (Blender's select history), since Merge at First or Last needs it and nothing else gives one; a change to the part
// carries the pick by position, never by index.
//
// Faces hidden in edit mode (Blender's H; the companion keeps them, core's hiddenFaceIndices finds them) can't be
// picked, nor the points and edges only they use: a click passes them by, and Select All, Invert, a box, a loop and a
// carry leave them out (setHidden, isHidden).
//
// On a body that keeps its lines (body/body-topology.ts) the points, edges and faces are its points, lines and areas. An edge is
// reached where its curve is drawn, a face is one area, named by its id, and a pick goes through a step by ids.
import * as api from '@drydock-soh/core/api';
import { unpackTopology, type Topology, type Welded } from '../../shared/packed-topology';
import { questions } from '../../shared/questions';
import { drawnPlaces, type DrawnPlaces } from './body/body-topology';

export type ElementMode = 'points' | 'edges' | 'faces';

/**
 * A pick kept by position, not by index (EditSelection.snapshot): the select mode and the picked points, edges (their
 * ends) or faces (their corners), in pick order. Only the mode's own list is filled.
 */
export interface PickSnapshot {
  readonly mode: ElementMode;
  readonly points: api.Vec3[];
  readonly edges: [api.Vec3, api.Vec3][];
  readonly faces: api.Vec3[][];
}

/**
 * `entries` sorted as a grid of `cellFt` cells scans them: by cell on x, then on y, then on z, and in the given order
 * within a cell. api.PointLookup breaks ties by the order entries are added, so a lookup built from this list breaks
 * them as the app's older grid lookups did (mirrorPick's and the move carry's), which scanned cells from low to high.
 */
export function inCellOrder<T extends { readonly at: readonly number[] }>(entries: readonly T[], cellFt: number): T[] {
  const cell = (x: number): number => Math.floor(x / cellFt);
  const keyed = entries.map((e) => ({ e, c: [cell(e.at[0]!), cell(e.at[1]!), cell(e.at[2]!)] }));
  // Array.prototype.sort is stable, so entries in one cell keep their order.
  keyed.sort((a, b) => a.c[0]! - b.c[0]! || a.c[1]! - b.c[1]! || a.c[2]! - b.c[2]!);
  return keyed.map((k) => k.e);
}

const welded = new WeakMap<readonly api.Face[], Topology>();
const facesOfTopology = new WeakMap<Topology, readonly api.Face[]>();

/**
 * The welded view of a part, cached by its faces array, so a part object is welded once. From the faces alone: which
 * of them are one face is their `group`, else core's quad pairs; no lines inside faces (topologyOfPart has them).
 */
export function topologyOf(faces: readonly api.Face[]): Topology {
  let t = welded.get(faces);
  if (!t) {
    const { points, edges, faces: corners4, corners, pairs } = api.meshTopology(faces);
    const face = faces.map((f, i) => f.group ?? Math.min(i, pairs[i] ?? i));
    t = { points, edges, faces: corners4, corners, face, inner: [] };
    welded.set(faces, t);
    facesOfTopology.set(t, faces);
  }
  return t;
}

/**
 * Takes `t` as the welded view of `faces`, as if topologyOf had made it: the document worker's, sent with a step on the
 * part being edited, so the page doesn't weld a big part again after each step (Task 10 review I-5). The same cache
 * rules hold: one view per faces array, and the view knows its faces. Only when it fits them: a corner list for each
 * face with one triangle for each of the face's own, each corner a point within the weld's reach (core's FUZZ, 1e-5 ft
 * a side) of the face's. False, keeping nothing, when it doesn't; topologyOf then welds the faces itself.
 */
export function adoptTopology(faces: readonly api.Face[], t: Topology): boolean {
  if (welded.has(faces)) return welded.get(faces) === t;
  if (t.faces.length !== faces.length || t.corners.length !== faces.length || t.face.length !== faces.length) return false;
  const near = (a: readonly number[], b: readonly number[]): boolean =>
    Math.abs(a[0]! - b[0]!) <= 2e-5 && Math.abs(a[1]! - b[1]!) <= 2e-5 && Math.abs(a[2]! - b[2]!) <= 2e-5;
  for (let f = 0; f < faces.length; f++) {
    const tris = faces[f]!.tris;
    const corners = t.corners[f]!;
    if (corners.length !== tris.length) return false;
    for (let j = 0; j < tris.length; j++) {
      for (let c = 0; c < 3; c++) {
        const p = t.points[corners[j]![c]!];
        if (!p || !near(p, tris[j]![c]!.pos)) return false;
      }
    }
  }
  welded.set(faces, t);
  facesOfTopology.set(t, faces);
  return true;
}

/** topologyOf for part `id` of `d`, whose drawn faces are `faces`: welded by the core where it holds the part, so that the faces aren't sent back to it. */
export function topologyOfPart(d: api.Design, id: number, faces: readonly api.Face[]): Topology {
  if (!welded.has(faces)) {
    const t = questions.topology({ design: d, companion: api.EMPTY_COMPANION }, id);
    if (t) adoptTopology(faces, unpackTopology(t));
  }
  return topologyOf(faces);
}

/** Takes the two ends of a path as the welded view of `faces`, its empty list: two points and the edge between them, so edit mode moves an end as it moves any point. */
export function adoptEnds(faces: readonly api.Face[], ends: readonly [api.Vec3, api.Vec3]): void {
  const t: Topology = { points: [ends[0], ends[1]], edges: [[0, 1]], faces: [], corners: [], face: [], inner: [] };
  welded.set(faces, t);
  facesOfTopology.set(t, faces);
}

/** Lookups on one welded view, built once and kept with it. */
interface Lookups {
  /** Edge index by its ends, lower first: "a,b". */
  readonly edge: Map<string, number>;
  /** Point index by its exact position, as core's loops give positions back. */
  readonly point: Map<string, number>;
}
const lookups = new WeakMap<Topology, Lookups>();
const pairKey = (a: number, b: number): string => (a < b ? `${a},${b}` : `${b},${a}`);
const posKey = (p: readonly number[]): string => `${p[0]},${p[1]},${p[2]}`;
/** Corner ids as a key: each once, ascending. */
const cornerKey = (c: readonly number[]): string => [...new Set(c)].sort((x, y) => x - y).join(',');

function lookupsOf(t: Topology): Lookups {
  let l = lookups.get(t);
  if (!l) {
    const edge = new Map<string, number>();
    t.edges.forEach(([a, b], i) => edge.set(pairKey(a, b), i));
    const point = new Map<string, number>();
    t.points.forEach((p, i) => {
      if (!point.has(posKey(p))) point.set(posKey(p), i);
    });
    l = { edge, point };
    lookups.set(t, l);
  }
  return l;
}

/** The faces of one welded view as the user sees them, built once and kept with it. */
interface Wholes {
  /** Each face's stored faces, ascending, by its number. */
  readonly stored: Map<number, number[]>;
  /** Its outline's edges, by its number. */
  readonly edges: Map<number, number[]>;
  /** The points of its outline, by its number. */
  readonly points: Map<number, number[]>;
  /** 1 for a point that lies inside a face, on no edge: it can't be picked and isn't drawn. */
  readonly inside: Uint8Array;
}
const wholes = new WeakMap<Topology, Wholes>();

function wholesOf(t: Topology): Wholes {
  let w = wholes.get(t);
  if (w) return w;
  const { edge } = lookupsOf(t);
  if (t.areas) {
    // An area's outline is its ring. (A diagonal of its triangles can be a line of the areas beside it.)
    const sides = (c: readonly number[]): number[] => c.flatMap((p, i) => edge.get(pairKey(p, c[(i + 1) % c.length]!)) ?? []);
    w = {
      stored: new Map(t.face.map((n) => [n, [n]])),
      edges: new Map(t.faces.map((c, f) => [f, unique(sides(c))])),
      points: new Map(t.faces.map((c, f) => [f, unique(c)])),
      inside: new Uint8Array(t.points.length),
    };
    wholes.set(t, w);
    return w;
  }
  const stored = new Map<number, number[]>();
  t.face.forEach((n, f) => {
    const l = stored.get(n);
    if (l) l.push(f);
    else stored.set(n, [f]);
  });
  const edges = new Map<number, number[]>();
  const points = new Map<number, number[]>();
  const onEdge = new Uint8Array(t.points.length);
  for (const [a, b] of t.edges) onEdge[a] = onEdge[b] = 1;
  const inside = new Uint8Array(t.points.length);
  for (const [n, fs] of stored) {
    // A side of a triangle that is an edge is on the outline (or a slit's): core leaves the others out of t.edges.
    const es = new Set<number>();
    for (const f of fs) {
      for (const c of t.corners[f] ?? []) {
        for (let i = 0; i < 3; i++) {
          const e = edge.get(pairKey(c[i]!, c[(i + 1) % 3]!));
          if (e !== undefined) es.add(e);
        }
      }
    }
    edges.set(n, [...es]);
    const ps = new Set<number>();
    for (const f of fs) {
      for (const p of t.faces[f]!) {
        if (onEdge[p]) ps.add(p);
        else inside[p] = 1;
      }
    }
    points.set(n, [...ps]);
  }
  w = { stored, edges, points, inside };
  wholes.set(t, w);
  return w;
}

/** The stored faces of the face stored face `f` is of, ascending. */
export const storedOfFace = (t: Topology, f: number): readonly number[] => wholesOf(t).stored.get(t.face[f]!) ?? [f];

/** Stored faces `is` with all the others of their faces, each once, in order. */
export const wholeFaces = (t: Topology, is: readonly number[]): number[] => unique(is.flatMap((f) => storedOfFace(t, f)));

/** How many faces the stored faces `is` are of. */
export const faceCount = (t: Topology, is: readonly number[]): number => new Set(is.map((f) => t.face[f])).size;

/** The outline edges of the whole face stored face `f` is of (none inside a face). */
export const edgesOfFace = (t: Topology, f: number): readonly number[] => wholesOf(t).edges.get(t.face[f]!) ?? [];

/** The points of the outline of the face stored face `f` is of. */
export const pointsOfFace = (t: Topology, f: number): readonly number[] => wholesOf(t).points.get(t.face[f]!) ?? [];

/** One stored face of each face among stored faces `is`, in their order: what walks a face's outline does so once. */
export const onePerFace = (t: Topology, is: readonly number[]): number[] => [...new Map(is.map((f) => [t.face[f], f])).values()];

/** The stored faces whose face `ok` says yes to, `ok` asked once a face. */
export function storedWhere(t: Topology, ok: (f: number) => boolean): number[] {
  const had = new Map<number, boolean>();
  return t.faces.flatMap((c, f) => {
    if (!c.length) return [];
    let v = had.get(t.face[f]!);
    if (v === undefined) had.set(t.face[f]!, (v = ok(f)));
    return v ? [f] : [];
  });
}

/** Whether point `p` lies inside a face, on no edge. */
export const insideFace = (t: Topology, p: number): boolean => wholesOf(t).inside[p] === 1;

/**
 * `points` and, with them, the points inside each face whose whole outline is among them: what a drag of `points`
 * moves, as core moves them.
 */
export function withInside(t: Topology, points: readonly number[]): number[] {
  const w = wholesOf(t);
  const on = new Set(points);
  const out = [...points];
  for (const [n, fs] of w.stored) {
    const ps = w.points.get(n)!;
    if (!ps.length || !ps.every((p) => on.has(p))) continue;
    for (const f of fs) {
      for (const p of t.faces[f]!) {
        if (w.inside[p] && !on.has(p)) {
          on.add(p);
          out.push(p);
        }
      }
    }
  }
  return out;
}

/**
 * The faces `t` was welded from, known for a topology from topologyOf. Any other is refused at once (the constructor
 * and carryTo ask), so a loop never fails later for want of the faces. A body's has none: its loops are the core's by ids
 * (api.bodyLoop).
 */
function facesOf(t: Topology, who: string): readonly api.Face[] {
  if (t.areas) return [];
  const faces = facesOfTopology.get(t);
  if (!faces) throw new Error(`${who}: the topology must come from topologyOf, which knows the part's faces`);
  return faces;
}

/** Newell's normal of the polygon through `ps` in order: its winding, as a direction. */
function newell(ps: readonly api.Vec3[]): api.Vec3 {
  const n: [number, number, number] = [0, 0, 0];
  ps.forEach((a, k) => {
    const b = ps[(k + 1) % ps.length]!;
    n[0] += (a[1] - b[1]) * (a[2] + b[2]);
    n[1] += (a[2] - b[2]) * (a[0] + b[0]);
    n[2] += (a[0] - b[0]) * (a[1] + b[1]);
  });
  return n;
}

/**
 * Faces hidden in edit mode on a welded view, with the points and edges only they use (Blender hides those with them):
 * a point or edge stays shown while any shown face uses it. Flags are 1 for hidden.
 */
export interface HiddenElements {
  /** The hidden faces, ascending. */
  readonly faces: readonly number[];
  readonly faceSet: ReadonlySet<number>;
  readonly points: Uint8Array;
  readonly edges: Uint8Array;
}

/** The elements of `t` hidden with faces `faces` (stored faces; each takes its whole face), or null when none is hidden. */
export function hiddenElements(t: Topology, faces: readonly number[]): HiddenElements | null {
  const list = wholeFaces(t, faces.filter((f) => f >= 0 && f < t.faces.length)).sort((a, b) => a - b);
  if (!list.length) return null;
  const faceSet = new Set(list);
  // Per point and per edge: how many faces use it, and how many of those are hidden.
  const pointUse = new Uint32Array(t.points.length);
  const pointHid = new Uint32Array(t.points.length);
  const edgeUse = new Uint32Array(t.edges.length);
  const edgeHid = new Uint32Array(t.edges.length);
  t.face.forEach((n, f) => {
    if (n !== f) return;
    const h = faceSet.has(f) ? 1 : 0;
    for (const p of pointsOfFace(t, f)) {
      pointUse[p]!++;
      pointHid[p]! += h;
    }
    for (const e of edgesOfFace(t, f)) {
      edgeUse[e]!++;
      edgeHid[e]! += h;
    }
  });
  const points = new Uint8Array(t.points.length);
  const edges = new Uint8Array(t.edges.length);
  for (let i = 0; i < points.length; i++) if (pointUse[i]! > 0 && pointHid[i] === pointUse[i]) points[i] = 1;
  for (let i = 0; i < edges.length; i++) if (edgeUse[i]! > 0 && edgeHid[i] === edgeUse[i]) edges[i] = 1;
  return { faces: list, faceSet, points, edges };
}

const isRefusal = (e: unknown): boolean => e instanceof Error && e.name === 'SohError';
const unique = (is: Iterable<number>): number[] => [...new Set(is)];

export class EditSelection {
  private t: Topology;
  private m: ElementMode;
  private list: number[] = [];
  private act: number | null = null;
  /**
   * Blender's select history: the elements picked by clicks, in click order (a face with all its stored faces), only those
   * still picked. A box with replace, a mode switch, Invert, None and a replacing loop clear it.
   */
  private hist: number[] = [];
  /** The short selector Select Similar gave, until the next change. */
  private short: { like: number[]; by: api.SimilarBy } | null = null;
  private readonly listeners = new Set<() => void>();
  /**
   * With live symmetry on: where a pick of element `i` in `mode` lands (its mirror on the kept half, or itself), as
   * Blender's X-Mirror acts on the mirrored counterpart. Null: picks are taken as they come.
   */
  private mirror: ((mode: ElementMode, i: number) => number) | null = null;
  /** The faces hidden in edit mode on this welded view, with the points and edges only they use; null for none. */
  private hid: HiddenElements | null = null;

  /** Starts in points mode, as Blender's edit mode does. */
  constructor(
    readonly part: number,
    topology: Topology,
    mode: ElementMode = 'points',
  ) {
    facesOf(topology, 'EditSelection');
    this.t = topology;
    this.m = mode;
  }

  get topology(): Topology {
    return this.t;
  }

  get mode(): ElementMode {
    return this.m;
  }

  /** Indices into topology.points / edges / faces for the mode, in pick order. */
  get picked(): readonly number[] {
    return this.list;
  }

  get active(): number | null {
    return this.act;
  }

  /**
   * The faces hidden in edit mode (api.hiddenFaceIndices on this welded view) become `faces`: they and the points and
   * edges only they use can't be picked, and leave the pick now. Listeners are told, so the overlay drawn without them.
   */
  setHidden(faces: readonly number[]): void {
    const next = hiddenElements(this.t, faces);
    const was = this.hid?.faces ?? [];
    const now = next?.faces ?? [];
    if (was.length === now.length && was.every((f, i) => f === now[i])) return;
    this.hid = next;
    this.set(this.list, this.act, true, this.short);
  }

  /** The hidden faces, ascending (setHidden): what the overlay and any other picker (X-ray's box) leave out. */
  get hiddenFaces(): readonly number[] {
    return this.hid?.faces ?? [];
  }

  /**
   * Whether element `i` of kind `mode` is hidden: a hidden face, a point or edge only hidden faces use, or a point
   * inside a face.
   */
  isHidden(mode: ElementMode, i: number): boolean {
    if (mode === 'points' && insideFace(this.t, i)) return true;
    const h = this.hid;
    if (!h) return false;
    return mode === 'faces' ? h.faceSet.has(i) : mode === 'points' ? h.points[i] === 1 : h.edges[i] === 1;
  }

  /** Whether element `i` of the mode is picked: itself, or with live symmetry on, its mirror on the kept half. */
  holds(i: number): boolean {
    return this.list.includes(this.mirror ? this.mirror(this.m, i) : i);
  }

  /** Whether element `i` of the mode lies on the half live symmetry replaces: a pick of it is taken as its mirror. */
  onFarHalf(i: number): boolean {
    return this.mirror !== null && this.mirror(this.m, i) !== i;
  }

  /**
   * Whether the pick order is known: true only when every picked element was picked by a click, one by one (Blender's
   * select history holds them all). Box select, a mode switch, a loop, All, Invert and Select Similar add elements with
   * no order, and Merge at First or Last needs one.
   */
  get orderKnown(): boolean {
    if (!this.list.length) return false;
    const h = new Set(this.hist);
    return this.list.every((x) => h.has(x));
  }

  /**
   * Sets how picks on the far half of a part with live symmetry are taken (see `mirror`), or null to take them as they
   * come; the pick there is now moves to the kept half at once.
   */
  setMirror(fn: ((mode: ElementMode, i: number) => number) | null): void {
    this.mirror = fn;
    if (fn && this.list.length) this.set(this.list, this.act);
  }

  /** `is` as the mirror takes them, each once, in order. */
  private mapped(is: readonly number[]): number[] {
    const fn = this.mirror;
    return fn ? unique(is.map((i) => fn(this.m, i))) : [...is];
  }

  /** How many elements the mode has. */
  private get count(): number {
    return this.m === 'points' ? this.t.points.length : this.m === 'edges' ? this.t.edges.length : this.t.faces.length;
  }

  /** `is` with every stored face of each face beside it in faces mode, each once; other modes as given. */
  private units(is: readonly number[]): number[] {
    return this.m === 'faces' ? wholeFaces(this.t, is) : unique(is);
  }

  /** The picked elements as the user counts them: in faces mode faces, not stored faces. */
  get pickedCount(): number {
    return this.m === 'faces' ? faceCount(this.t, this.list) : this.list.length;
  }

  /**
   * Blender's conversion. Up (points to edges to faces) keeps the elements whose corners are all picked (a face: all
   * the points of its outline, or all its sides); down gives every point (or every side) of the picked faces' outlines,
   * in pick order.
   */
  setMode(mode: ElementMode): void {
    if (mode === this.m) return;
    const next = this.converted(mode);
    this.m = mode;
    this.list = [];
    this.act = null;
    this.hist = [];
    // Converted elements have no click order, and none of them is active.
    this.set(next, null, true);
  }

  /** The pick converted to `mode` (another mode than its own) as setMode converts it, in pick order. */
  private converted(mode: ElementMode): number[] {
    const from = this.m;
    const t = this.t;
    if (mode === 'points') {
      return unique(from === 'edges' ? this.list.flatMap((e) => t.edges[e]!) : onePerFace(t, this.list).flatMap((f) => pointsOfFace(t, f)));
    }
    if (mode === 'edges' && from === 'faces') return unique(onePerFace(t, this.list).flatMap((f) => edgesOfFace(t, f)));
    if (mode === 'edges') {
      const on = new Set(this.list);
      return t.edges.flatMap(([a, b], i) => (on.has(a) && on.has(b) ? [i] : []));
    }
    // Up to faces, from points or edges.
    const on = new Set(this.list);
    const sides = from === 'points' ? pointsOfFace : edgesOfFace;
    return storedWhere(t, (f) => {
      const all = sides(t, f);
      return all.length > 0 && all.every((x) => on.has(x));
    });
  }

  /**
   * A click on element `i` (null: on nothing). Without `add` it picks `i` alone, or clears on nothing. With `add`
   * (Shift), as Blender: an unpicked or picked but inactive `i` becomes active and last in the pick order, and the
   * active one is removed, the last left becoming active. In faces mode the whole face goes.
   */
  click(i: number | null, add: boolean): void {
    // A hidden element can't be clicked: the click lands on nothing.
    if (i !== null && this.isHidden(this.m, i)) i = null;
    if (i === null) {
      if (!add) this.set([], null);
      return;
    }
    if (this.mirror) i = this.mirror(this.m, i);
    // Its mirror on the kept half may be hidden too: then the click lands on nothing, as above.
    if (this.isHidden(this.m, i)) {
      if (!add) this.set([], null);
      return;
    }
    const unit = this.units([i]);
    if (!add) {
      this.hist = [...unit];
      return this.set(unit, i);
    }
    const rest = this.list.filter((x) => !unit.includes(x));
    this.hist = this.hist.filter((x) => !unit.includes(x));
    // Blender's XOR pick: only the active element (a whole face) is removed; a picked, inactive one becomes
    // active and moves to the end of the order, as an unpicked one does. After a removal the last one clicked that is
    // still picked becomes active, or none.
    if (this.act !== null && unit.includes(this.act)) return this.set(rest, this.hist[this.hist.length - 1] ?? null);
    this.hist.push(...unit);
    this.set([...rest, ...unit], i);
  }

  /**
   * Box select and the like: `is` replaces the pick, is added to it, or is taken from it. Replace clears the click order
   * and the active element, as Blender's box does; add and remove keep the active one while it is picked.
   */
  setMany(is: readonly number[], how: 'replace' | 'add' | 'remove'): void {
    const unit = this.units(this.mapped(is));
    const gone = new Set(unit);
    if (how === 'replace') {
      this.hist = [];
      return this.set(unit, null);
    }
    const next = how === 'add' ? unique([...this.list, ...unit]) : this.list.filter((x) => !gone.has(x));
    this.set(next, this.act !== null && next.includes(this.act) ? this.act : null);
  }

  /**
   * The loop through `edge` (an index into topology.edges): in points and edges modes core's edgeLoop (points: the
   * edges' corners), in faces mode core's faceLoop. Without `add` it replaces the pick. With `add` (Shift+Alt, Blender's
   * toggle) it joins the pick, or, when the clicked edge is already picked (points mode: both its ends; faces mode: its
   * faces), takes the loop away. As Blender does, the clicked edge becomes active in edges mode, and with `near` (the
   * pointer's place on the part) the edge's end nearer it in points mode or its face nearer it in faces mode. Returns
   * false, and changes nothing, when there is no loop there (faceLoop finds no face to cross, or core refuses the
   * edge), so the view can say so (TEXT.model.noLoop).
   */
  loop(edge: number, add: boolean, near?: api.Vec3): boolean {
    const t = this.t;
    if (t.areas) return false;
    const faces = facesOf(t, 'EditSelection.loop');
    const ref = this.edgeRef(edge);
    let answer: { edges: readonly { a: api.Vec3; b: api.Vec3 }[] } | { faces: readonly number[] };
    try {
      answer = this.m === 'faces' ? { faces: api.faceLoop(faces, ref) } : { edges: api.edgeLoop(faces, ref) };
    } catch (e) {
      if (!isRefusal(e)) throw e;
      return false;
    }
    return this.takeLoop(edge, answer, add, near);
  }

  /** Edge `edge` as core names one: its ends' positions. */
  edgeRef(edge: number): api.EdgeRef {
    const [x, y] = this.t.edges[edge]!;
    return { a: [...this.t.points[x]!] as api.Vec3, b: [...this.t.points[y]!] as api.Vec3 };
  }

  /** What core is asked for a loop through an edge in this mode: the face loop in faces mode, else the edge loop. */
  get loopKind(): 'edgeLoop' | 'faceLoop' {
    return this.m === 'faces' ? 'faceLoop' : 'edgeLoop';
  }

  /**
   * loop() with core's answer already in hand (the document worker's, so the page needn't weld the part): the edge
   * loop's edges as positions, or the face loop's faces. False, changing nothing, when it holds nothing in this view.
   */
  takeLoop(edge: number, answer: { edges: readonly { a: api.Vec3; b: api.Vec3 }[] } | { faces: readonly number[] }, add: boolean, near?: api.Vec3): boolean {
    const t = this.t;
    const [x, y] = t.edges[edge]!;
    let found: number[];
    if ('faces' in answer) {
      found = answer.faces.filter((f) => f >= 0 && f < t.faces.length);
    } else {
      const { edge: byEnds, point } = lookupsOf(t);
      const ends = answer.edges.map((r) => [point.get(posKey(r.a)), point.get(posKey(r.b))] as const);
      found =
        this.m === 'edges'
          ? ends.flatMap(([a, b]) => {
              const e = a === undefined || b === undefined ? undefined : byEnds.get(pairKey(a, b));
              return e === undefined ? [] : [e];
            })
          : ends.flatMap(([a, b]) => [a, b].filter((p): p is number => p !== undefined));
    }
    if (!found.length) return false;
    const unit = this.units(found);
    // The faces on the clicked edge (faces mode): the ones the toggle tests and the active one comes from.
    const edgeFaces = this.m === 'faces' ? unit.filter((f) => edgesOfFace(t, f).includes(edge)) : [];
    const on = new Set(this.list);
    const clickedPicked =
      this.m === 'points' ? on.has(x) && on.has(y) : this.m === 'edges' ? on.has(edge) : edgeFaces.length > 0 && this.units(edgeFaces).every((f) => on.has(f));
    if (add && clickedPicked) {
      const gone = new Set(unit);
      const next = this.list.filter((i) => !gone.has(i));
      this.hist = this.hist.filter((i) => !gone.has(i));
      this.set(next, this.act !== null && !gone.has(this.act) ? this.act : (this.hist[this.hist.length - 1] ?? null));
      return true;
    }
    const next = add ? unique([...this.list, ...unit]) : unit;
    if (!add) this.hist = [];
    const dist2 = (p: api.Vec3): number => (p[0] - near![0]) ** 2 + (p[1] - near![1]) ** 2 + (p[2] - near![2]) ** 2;
    const mid = (f: number): api.Vec3 => {
      const c = pointsOfFace(t, f);
      const sum = (k: number): number => c.reduce((s, p) => s + t.points[p]![k]!, 0) / c.length;
      return [sum(0), sum(1), sum(2)];
    };
    let act: number | null = null;
    if (this.m === 'edges') act = edge;
    else if (near && this.m === 'points') act = dist2(t.points[y]!) < dist2(t.points[x]!) ? y : x;
    else if (near && edgeFaces.length) act = edgeFaces.reduce((b, f) => (dist2(mid(f)) < dist2(mid(b)) ? f : b));
    if (act !== null) {
      const u = this.units([act]);
      this.hist = [...this.hist.filter((i) => !u.includes(i)), ...u];
    } else if (add && this.act !== null && next.includes(this.act)) {
      act = this.act;
    }
    this.set(next, act);
    return true;
  }

  /**
   * Every shown element of the mode not picked, as the core edits take elements (null when there is none): what
   * Hide Unselected (Shift+H) hides.
   */
  unpicked(): api.MeshElements | null {
    const on = new Set(this.list);
    const rest = Array.from({ length: this.count }, (_, i) => i).filter((i) => !on.has(i) && !this.isHidden(this.m, i));
    return this.selector(this.m, rest);
  }

  /** Adds faces `faces` to the pick as the mode's elements (their corners, their sides, or themselves): Blender's Reveal picks what it shows. */
  addFaces(faces: readonly number[]): void {
    const t = this.t;
    const is = this.m === 'points' ? faces.flatMap((f) => pointsOfFace(t, f)) : this.m === 'edges' ? faces.flatMap((f) => edgesOfFace(t, f)) : faces;
    this.setMany(unique(is), 'add');
  }

  /** Select All (A). */
  all(): void {
    const next = unique([...this.list, ...Array.from({ length: this.count }, (_, i) => i)]);
    this.set(next, this.act);
  }

  /** Select None (Alt+A). */
  none(): void {
    this.hist = [];
    this.set([], null);
  }

  /** Invert (Ctrl+I): what wasn't picked, ascending; nothing stays active. A face's stored faces stay together. */
  invert(): void {
    const on = new Set(this.list);
    this.hist = [];
    this.set(Array.from({ length: this.count }, (_, i) => i).filter((i) => !on.has(i)), null);
  }

  /** Whether element `i` of the mode counts as picked: itself, or with live symmetry on, its mirror on the kept half. */
  private isOn(on: ReadonlySet<number>, i: number): boolean {
    return on.has(this.mirror ? this.mirror(this.m, i) : i);
  }

  /** The faces shown (not hidden in edit mode) with a corner among `pts`. */
  private shownFacesAround(pts: ReadonlySet<number>): number[] {
    return this.t.faces.flatMap((_, f) => (!this.isHidden('faces', f) && pointsOfFace(this.t, f).some((p) => pts.has(p)) ? [f] : []));
  }

  /**
   * Select More (Ctrl+Numpad +), Blender's with Face Step on (its default): every element of the shown faces around the
   * pick joins it. A point grows to all the points of the faces round it, an edge to all the edges of the faces round
   * its ends, a face to the faces sharing a point with it (a face's stored faces together). Hidden elements are never
   * added. Tells listeners once, and nothing when there is nothing to add. Not an undo step.
   */
  grow(): void {
    if (!this.list.length) return;
    const t = this.t;
    const on = new Set(this.list);
    const around = this.shownFacesAround(new Set(this.pointIndices()));
    const add =
      this.m === 'points'
        ? around.flatMap((f) => pointsOfFace(t, f))
        : this.m === 'edges'
          ? around.flatMap((f) => edgesOfFace(t, f))
          : around;
    this.setMany(unique(add).filter((i) => !this.isOn(on, i) && !this.isHidden(this.m, i)), 'add');
  }

  /**
   * Select Less (Ctrl+Numpad -), grow's rule in reverse (Blender's Face Step): a picked element leaves when a shown face
   * around it has an element not picked (a corner, a side, or the face itself, by the mode). Hidden faces count as
   * neither a neighbor nor a hole, and the part's open border alone takes nothing, so a fully picked open mesh stays
   * as it is. Tells listeners once, and nothing when nothing leaves. Not an undo step.
   */
  shrink(): void {
    if (!this.list.length) return;
    const t = this.t;
    const on = new Set(this.list);
    // The points touched by a shown face that has an unpicked element.
    const open = new Set<number>();
    t.faces.forEach((_, f) => {
      if (this.isHidden('faces', f)) return;
      const c = pointsOfFace(t, f);
      const unpicked =
        this.m === 'points'
          ? c.some((p) => !this.isOn(on, p))
          : this.m === 'edges'
            ? edgesOfFace(t, f).some((e) => !this.isOn(on, e) && !this.isHidden('edges', e))
            : !this.isOn(on, f);
      if (unpicked) for (const p of c) open.add(p);
    });
    const ends = (i: number): readonly number[] => (this.m === 'points' ? [i] : this.m === 'edges' ? t.edges[i]! : pointsOfFace(t, i));
    this.setMany(this.list.filter((i) => ends(i).some((p) => open.has(p))), 'remove');
  }

  /**
   * Select Similar, faces mode only: adds every face of `faces` (the part's stored faces, whose
   * indices are the topology's) alike to any picked face by `by`, through api.similarFaces, so the rule is core's. The
   * seeds stay picked and the active face stays active. Returns false and changes nothing in points or edges mode or
   * with no face picked (the menu greys the entries then).
   */
  similar(by: api.SimilarBy, faces: readonly api.Face[]): boolean {
    if (this.m !== 'faces' || !this.list.length) return false;
    return this.takeSimilar(by, api.similarFaces(faces, this.seeds(), by));
  }

  /** The picked faces, ascending: the seeds Select Similar starts from. */
  seeds(): number[] {
    return [...this.list].sort((a, b) => a - b);
  }

  /** similar() with core's answer already in hand (`found`, from the document worker for these seeds and `by`). */
  takeSimilar(by: api.SimilarBy, found: readonly number[]): boolean {
    if (this.m !== 'faces' || !this.list.length) return false;
    const seeds = this.seeds();
    const on = new Set(this.list);
    // The short form names stored faces, and an area is none.
    this.set(this.units([...this.list, ...found.filter((f) => !on.has(f))]), this.act, false, this.t.areas ? null : { like: seeds, by });
    return true;
  }

  // ------------------------------------------------------------------ by the part's stored faces

  /**
   * The pick read as faces, by the part's stored faces, ascending: what paints them, lays textures on them or takes them out of
   * the part goes by those. On a body they are what lies on the areas; on any other part they are the faces themselves.
   */
  storedFaces(): number[] {
    const list = this.m === 'faces' ? this.list : this.converted('faces');
    const { areas, stored } = this.t;
    return (areas ? unique(list.flatMap((f) => stored?.[f] ?? [])) : [...list]).sort((a, b) => a - b);
  }

  /** The pick read as edges, each by its ends in the part: a body's line is as many as it is drawn in. What marks seams, or edges for a tool that knows no body, goes by those. */
  storedEdges(): { a: api.Vec3; b: api.Vec3 }[] {
    const { curves, edges, points } = this.t;
    const at = (p: readonly number[]): api.Vec3 => [p[0]!, p[1]!, p[2]!];
    return (this.m === 'edges' ? this.list : this.converted('edges')).flatMap((e) => {
      const c = curves?.[e] ?? edges[e]!.map((i) => points[i]!);
      return c.slice(1).map((p, i) => ({ a: at(c[i]!), b: at(p) }));
    });
  }

  /** The faces that the part's stored faces `faces` are of: themselves, or on a body the areas they lie on. One on no area is left out, as a cut's wall. */
  ofStored(faces: readonly number[]): number[] {
    const { areas, stored } = this.t;
    if (!areas) return [...faces];
    const on = new Set(faces);
    return areas.flatMap((_, f) => (stored?.[f]?.some((x) => on.has(x)) ? [f] : []));
  }

  /**
   * The selector the core edits take: points as positions in pick order (click order when orderKnown); edges as { a, b }; faces as { faces },
   * ascending, or, right after similar() and until any other change, { like: seeds, by }, which resolves to the same
   * faces in core and keeps get_selection short. On a body, faces are { areas }, by their ids. Null when nothing is picked.
   */
  elements(): api.MeshElements | null {
    if (this.m === 'faces' && this.short && this.list.length) return { like: [...this.short.like], by: this.short.by };
    return this.selector(this.m, this.list);
  }

  /**
   * The pick read in `mode`, as the Delete menu's entries take it: in the pick's own mode, elements() itself; in
   * another, the pick converted as setMode converts it, Blender's way. Points: every point of the pick. Edges: from
   * points, every edge with both ends picked (a quad's diagonal is no edge, so a quad's four corners give its four
   * sides); from faces, the faces' sides. Faces: from points, every face with all its outline's points picked, from
   * edges every face with all its sides picked (a whole face, so a quad stored as two tri faces gives both). Null when
   * that leaves nothing.
   */
  elementsAs(mode: ElementMode): api.MeshElements | null {
    if (mode === this.m) return this.elements();
    return this.selector(mode, this.converted(mode));
  }

  /** The selector for elements `list` of kind `mode`; null for none. */
  private selector(mode: ElementMode, list: readonly number[]): api.MeshElements | null {
    if (!list.length) return null;
    const t = this.t;
    if (mode === 'points') return { points: list.map((i) => [...t.points[i]!] as api.Vec3) };
    if (mode === 'edges') {
      return { edges: list.map((e) => ({ a: [...t.points[t.edges[e]![0]]!] as api.Vec3, b: [...t.points[t.edges[e]![1]]!] as api.Vec3 })) };
    }
    const faces = [...list].sort((a, b) => a - b);
    return t.areas ? { areas: faces.map((f) => t.areas![f]!) } : { faces };
  }

  /**
   * The welded points the picked elements use, each once, ascending: a face's are its outline's. A drag moves these and
   * the points inside them (withInside).
   */
  pointIndices(): number[] {
    const t = this.t;
    const ids = this.m === 'points' ? this.list : this.m === 'edges' ? this.list.flatMap((e) => t.edges[e]!) : onePerFace(t, this.list).flatMap((f) => pointsOfFace(t, f));
    return unique(ids).sort((a, b) => a - b);
  }

  /**
   * The pivot G, R and S use: the picked points' median point (their mean, each point once), Blender's default pivot
   * in edit mode.
   */
  pivot(): api.Vec3 | null {
    const ids = this.pointIndices();
    if (!ids.length) return null;
    const sum = [0, 0, 0];
    for (const i of ids) {
      const p = this.t.points[i]!;
      for (let k = 0; k < 3; k++) sum[k]! += p[k]!;
    }
    return [sum[0]! / ids.length, sum[1]! / ids.length, sum[2]! / ids.length];
  }

  /**
   * The active element's center, the Active Element pivot: the point itself, an edge's middle, or the mean of the
   * points of a face's outline. Null when no element is active.
   */
  activeCenter(): api.Vec3 | null {
    const a = this.act;
    if (a === null) return null;
    const t = this.t;
    const ids = this.m === 'points' ? [a] : this.m === 'edges' ? t.edges[a]! : pointsOfFace(t, a);
    const sum = [0, 0, 0];
    for (const i of ids) for (let k = 0; k < 3; k++) sum[k]! += t.points[i]![k]!;
    return [sum[0]! / ids.length, sum[1]! / ids.length, sum[2]! / ids.length];
  }

  /**
   * The part changed (an undo, Claude's edit, a merge): points stay picked by position, edges while both ends still
   * exist, and a face by its outline (matched within api.FUZZ on every axis, as core welds), else by the corners of its
   * stored faces, so that one that was joined or taken apart stays, else by the faces its points were cut into (a fold);
   * the rest drop. The short Select
   * Similar form ends, as the faces it named may have moved. Listeners are told, since the indices are new.
   *
   * `moved`: after a confirmed G, R or S on the pick, its undo or its redo, where each picked point went (MoveMemory
   * gives it). The picked points' old positions are mapped through it before matching, so the pick follows the points,
   * as Blender's does.
   *
   * `hidden`: the faces hidden on the new view (api.hiddenFaceIndices), which leave the pick; none when left out.
   *
   * On a body a point, a line and an area stay picked by their ids, wherever the step put them. Only where `moved` leads a
   * point to another one, as an extrude and a merge do, that one is picked. An area that bent and was parted round a new
   * point in its middle stays picked as its pieces.
   */
  carryTo(next: Topology, moved?: (p: api.Vec3) => api.Vec3, hidden: readonly number[] = []): void {
    facesOf(next, 'EditSelection.carryTo');
    const old = this.t;
    // The lookups on the new view are built only when there is a pick to carry: on a big part they cost about 80 ms.
    // A point is found within api.FUZZ on every axis (the weld's own test), the lowest index winning, as core welds.
    let find: api.PointLookup<number> | null = null;
    const memo = new Map<number, number>();
    const kin = keptIds(old, next);
    const to = (p: number): number => {
      let v = memo.get(p);
      if (v === undefined) {
        const [was, at] = [old.points[p]!, moved ? moved(old.points[p]!) : old.points[p]!];
        if (kin && at === was) v = kin.point(p);
        if (v === undefined) {
          find ??= new api.PointLookup(next.points.map((q, i) => ({ at: q, value: i })), api.FUZZ, { first: true });
          v = find.near(at) ?? kin?.point(p) ?? -1;
        }
        memo.set(p, v);
      }
      return v;
    };
    /** The new view's faces by their outlines and by their stored faces' corners, and round each point. */
    let index: { outline: Map<string, number[][]>; face: Map<string, number[][]>; around: Map<number, number[]> } | null = null;
    const indexed = (): NonNullable<typeof index> => {
      if (index) return index;
      index = { outline: new Map(), face: new Map(), around: new Map() };
      const push = <K>(m: Map<K, number[][]>, k: K, u: number[]): void => {
        const l = m.get(k);
        if (l) l.push(u);
        else m.set(k, [u]);
      };
      for (let f = 0; f < next.faces.length; f++) {
        push(index.face, cornerKey(next.faces[f]!), [f]);
        if (next.face[f] !== f) continue;
        const points = pointsOfFace(next, f);
        push(index.outline, cornerKey(points), [...storedOfFace(next, f)]);
        for (const p of points) {
          const l = index.around.get(p);
          if (l) l.push(f);
          else index.around.set(p, [f]);
        }
      }
      return index;
    };
    const normal = (mesh: Topology, fs: readonly number[], at: (p: number) => number): api.Vec3 =>
      fs.map((f) => newell(mesh.faces[f]!.map((p) => next.points[at(p)] ?? mesh.points[p]!))).reduce((a, b) => [a[0] + b[0], a[1] + b[1], a[2] + b[2]], [0, 0, 0] as api.Vec3);
    const facesUnit = new Map<number, number[]>();
    /**
     * Faces mode: the new stored faces an old face became. Among faces on the same corners the one wound the same way
     * wins (the back face of a two-sided plate stays the back face).
     */
    const unitOf = (i: number): number[] => {
      const known = facesUnit.get(old.face[i]!);
      if (known) return known;
      if (kin) {
        const area = kin.area(i);
        const now = area === undefined ? kin.round(pointsOfFace(old, i)) : [area];
        if (now.length) {
          facesUnit.set(old.face[i]!, now);
          return now;
        }
      }
      const olds = storedOfFace(old, i);
      const mine = pointsOfFace(old, i).map(to);
      let found: number[] = [];
      if (mine.length && mine.every((q) => q >= 0)) {
        const n = normal(old, olds, to);
        const way = (fs: readonly number[]): boolean => {
          const m = normal(next, fs, (p) => p);
          return n[0] * m[0] + n[1] * m[1] + n[2] * m[2] > 0;
        };
        const choose = (cands: number[][] | undefined, mineWay: (fs: number[]) => boolean): number[] | null =>
          cands?.length ? (cands.find(mineWay) ?? cands[0]!) : null;
        found = choose(indexed().outline.get(cornerKey(mine)), way) ?? [];
        if (!found.length) {
          const halves = olds.map((f) => choose(indexed().face.get(cornerKey(old.faces[f]!.map(to))), way));
          if (halves.every((h) => h)) found = halves.flatMap((h) => h!);
        }
        if (!found.length) {
          // The pieces of it: the faces on its points alone that face its way and between them hold every one.
          const points = new Set(mine);
          const pieces = unique(mine.flatMap((p) => indexed().around.get(p) ?? [])).filter(
            (f) => pointsOfFace(next, f).every((p) => points.has(p)) && way(storedOfFace(next, f)),
          );
          const covered = new Set(pieces.flatMap((f) => pointsOfFace(next, f)));
          if (mine.every((p) => covered.has(p))) found = pieces;
        }
        found = wholeFaces(next, found);
      }
      facesUnit.set(old.face[i]!, found);
      return found;
    };
    /** One element's new index: points by position, edges by their ends, a face as its stored face on the same corners. */
    const one = (i: number): number | undefined => {
      if (this.m === 'points') {
        const q = to(i);
        return q < 0 ? undefined : q;
      }
      if (this.m === 'edges') {
        const [a, b] = old.edges[i]!.map(to) as [number, number];
        return (a < 0 || b < 0 ? undefined : lookupsOf(next).edge.get(pairKey(a, b))) ?? kin?.line(i);
      }
      const u = unitOf(i);
      const k = cornerKey(old.faces[i]!.map(to));
      return u.find((f) => cornerKey(next.faces[f]!) === k) ?? u[0];
    };
    const carry = (is: readonly number[]): number[] =>
      unique(is.flatMap((i) => (this.m === 'faces' ? unitOf(i) : [one(i)].filter((j): j is number => j !== undefined))));
    this.hid = hiddenElements(next, hidden);
    const kept = carry(this.list).filter((i) => !this.isHidden(this.m, i));
    const act = this.act === null ? undefined : one(this.act);
    this.t = next;
    this.short = null;
    this.list = kept;
    this.hist = carry(this.hist).filter((x) => kept.includes(x));
    this.act = act !== undefined && kept.includes(act) ? act : null;
    this.tell();
  }

  /** The pick by position (PickSnapshot), so restore() can take it again on another welded view of the part. */
  snapshot(): PickSnapshot {
    const t = this.t;
    const at = (i: number): api.Vec3 => [...t.points[i]!] as api.Vec3;
    return {
      mode: this.m,
      points: this.m === 'points' ? this.list.map(at) : [],
      edges: this.m === 'edges' ? this.list.map((e) => [at(t.edges[e]![0]), at(t.edges[e]![1])]) : [],
      faces: this.m === 'faces' ? this.list.map((f) => t.faces[f]!.map(at)) : [],
    };
  }

  /**
   * Takes `s` again on the welded view the selection has now, in its select mode: each point, edge or face whose
   * points all still exist (within api.FUZZ on every axis, as core welds); the rest are left out. Blender brings the
   * pick from before back on the undo of a merge; this is how (MoveMemory's `restore`). No element is active after it.
   */
  restore(s: PickSnapshot): void {
    const t = this.t;
    const find = new api.PointLookup(t.points.map((at, i) => ({ at, value: i })), api.FUZZ, { first: true });
    const idx = (p: api.Vec3): number => find.near(p) ?? -1;
    let next: number[];
    if (s.mode === 'points') {
      next = s.points.map(idx).filter((i) => i >= 0);
    } else if (s.mode === 'edges') {
      const { edge } = lookupsOf(t);
      next = s.edges.flatMap(([a, b]) => {
        const [i, j] = [idx(a), idx(b)];
        const e = i < 0 || j < 0 ? undefined : edge.get(pairKey(i, j));
        return e === undefined ? [] : [e];
      });
    } else {
      // A face by its own corners; of several on the same corners (a two-sided plate), the one wound the same way.
      const face = new Map<string, number[]>();
      t.faces.forEach((c, f) => {
        const k = cornerKey(c);
        const l = face.get(k);
        if (l) l.push(f);
        else face.set(k, [f]);
      });
      next = s.faces.flatMap((ps) => {
        const ids = ps.map(idx);
        if (ids.some((i) => i < 0)) return [];
        const cands = face.get(cornerKey(ids)) ?? [];
        const n = newell(ps);
        const f = cands.find((c) => {
          const m = newell(t.faces[c]!.map((q) => t.points[q]!));
          return n[0] * m[0] + n[1] * m[1] + n[2] * m[2] > 0;
        }) ?? cands[0];
        return f === undefined ? [] : [f];
      });
    }
    this.m = s.mode;
    this.hist = [];
    this.set(this.units(unique(next)), null, true);
  }

  onChange(fn: () => void): () => void {
    this.listeners.add(fn);
    return () => void this.listeners.delete(fn);
  }

  /** The pick becomes `next` with `act` active; listeners are told when either changed (or `force`). Any change ends the short form. */
  private set(next: number[], act: number | null, force = false, short: EditSelection['short'] = null): void {
    // With live symmetry on, whatever made the pick (a loop, All, a carry after a step), it shows on the kept half.
    if (this.mirror) {
      const was = next;
      next = this.units(this.mapped(next));
      // Select Similar's short form names the faces as found; once some moved to the kept half it no longer does.
      if (next.length !== was.length || next.some((x, i) => x !== was[i])) short = null;
      if (act !== null) act = this.mirror(this.m, act);
      if (this.hist.length) this.hist = this.mapped(this.hist);
    }
    // Hidden elements are never picked, whatever made the pick (All, Invert, a box, a loop, a mode switch), mirrored
    // onto the kept half by live symmetry or not.
    if (this.hid || this.m === 'points') {
      const was = next;
      next = next.filter((i) => !this.isHidden(this.m, i));
      if (next.length !== was.length) short = null;
      if (act !== null && this.isHidden(this.m, act)) act = null;
    }
    const same = next.length === this.list.length && next.every((x, i) => x === this.list[i]) && act === this.act;
    this.short = short;
    if (this.hist.length) {
      const on = new Set(next);
      this.hist = this.hist.filter((x) => on.has(x));
    }
    if (same && !force) return;
    this.list = next;
    this.act = act;
    this.tell();
  }

  private tell(): void {
    for (const fn of [...this.listeners]) fn();
  }
}

/** Where the points, lines and areas of a body's topology are in another of the same body. */
interface Kin {
  point(i: number): number | undefined;
  line(i: number): number | undefined;
  area(i: number): number | undefined;
  /** The pieces of an area with points `ring` (of the old one) that the core parted round a new point: all areas there, when their old points are the ring's and no others. */
  round(ring: readonly number[]): number[];
}

/** The same by ids; null for topologies of faces, and of two bodies. */
function keptIds(old: Topology, next: Topology): Kin | null {
  if (!old.ids || !next.ids || !old.areas || !next.areas || old.of?.part !== next.of?.part || old.of?.cut !== next.of?.cut) return null;
  const by = (was: ArrayLike<number>, now: ArrayLike<number>): ((i: number) => number | undefined) => {
    let at: Map<number, number> | null = null;
    return (i) => (at ??= new Map(Array.from(now, (id, k) => [id, k]))).get(was[i]!);
  };
  const point = by(old.ids.points, next.ids.points);
  /** By new point, the areas there. */
  let middles: Map<number, number[]> | null = null;
  let had: Set<number> | null = null;
  const round = (ring: readonly number[]): number[] => {
    had ??= new Set(Array.from(old.ids!.points));
    const fresh = (p: number): boolean => !had!.has(next.ids!.points[p]!);
    if (!middles) {
      middles = new Map();
      next.faces.forEach((c, f) => c.forEach((p) => fresh(p) && middles!.set(p, [...(middles!.get(p) ?? []), f])));
    }
    const mine = new Set(ring.map((p) => point(p) ?? -1));
    for (const areas of middles.values()) {
      const theirs = new Set(areas.flatMap((f) => next.faces[f]!.filter((p) => !fresh(p))));
      if (theirs.size === mine.size && [...theirs].every((p) => mine.has(p))) return areas;
    }
    return [];
  };
  return { point, line: by(old.ids.lines, next.ids.lines), area: by(old.areas, next.areas), round };
}

/**
 * Whether line `e` of a body is in sight, for a box: more than half of the places it is drawn through are. A straight one has
 * two, its ends, and needs both, as every edge does; a curved one that comes round the outline is taken with the larger part
 * of it on this side.
 */
export function lineInSight(d: DrawnPlaces, e: number, visible: (place: number) => boolean): boolean {
  const [from, to] = [d.from[e]!, d.from[e + 1]!];
  let seen = 0;
  for (let i = from; i < to; i++) if (visible(i)) seen++;
  return 2 * seen > to - from;
}

/** Squared distance from `p` to the segment a-b, on screen. */
function segmentDist2(p: readonly [number, number], a: readonly [number, number], b: readonly [number, number]): number {
  const dx = b[0] - a[0];
  const dy = b[1] - a[1];
  const l2 = dx * dx + dy * dy;
  const s = l2 > 0 ? Math.max(0, Math.min(1, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2)) : 0;
  const x = a[0] + s * dx - p[0];
  const y = a[1] + s * dy - p[1];
  return x * x + y * y;
}

/**
 * The element nearest the pointer, Blender's way: points and edges within `radiusPx` on screen, the nearest winning,
 * among those `visible` says are not hidden (an edge needs both ends visible, as in inBox); faces: the stored face the
 * ray hit (`hitFace`, from the scene's drawn-triangle map, Task 10). `visible` is asked only about elements already
 * within reach, since a depth-buffer read for each of 100 000 points on every pointer move costs too much. `pickable`
 * leaves elements of the mode out (those hidden in edit mode: EditSelection.isHidden), so the next nearest wins.
 *
 * A body's line is measured to where it is drawn, stretch by stretch, and a stretch needs both its ends in sight. `visible`
 * and `cut` go by drawnPlaces' numbers then.
 */
export function nearestElement(
  mode: ElementMode,
  t: Welded & Pick<Partial<Topology>, 'curves' | 'skin'>,
  px: readonly [number, number],
  project: (p: api.Vec3) => readonly [number, number],
  hitFace: number | null,
  visible: (point: number) => boolean,
  radiusPx = 12,
  pickable: (i: number) => boolean = () => true,
  cut: KeptCut | null = null,
): number | null {
  if (mode === 'faces') return hitFace !== null && pickable(hitFace) ? hitFace : null;
  let best: number | null = null;
  let bestD = radiusPx * radiusPx;
  if (mode === 'points') {
    t.points.forEach((p, i) => {
      const s = project(p);
      const d = (s[0] - px[0]) ** 2 + (s[1] - px[1]) ** 2;
      if (d <= bestD && pickable(i) && visible(i)) [best, bestD] = [i, d];
    });
    return best;
  }
  const drawn = drawnPlaces(t);
  const places = drawn?.points ?? t.points;
  const screen = new Map<number, readonly [number, number]>();
  const at = (i: number): readonly [number, number] => {
    let s = screen.get(i);
    if (!s) screen.set(i, (s = project(places[i]!)));
    return s;
  };
  const shown = new Map<number, boolean>();
  const seen = (i: number): boolean => {
    let v = shown.get(i);
    if (v === undefined) shown.set(i, (v = visible(i)));
    return v;
  };
  if (drawn) {
    t.edges.forEach((_, i) => {
      for (let k = drawn.from[i]!; k + 1 < drawn.from[i + 1]!; k++) {
        const seg = cut ? cut.segment(k, k + 1) : null;
        if (cut && !seg) continue;
        const d = seg ? segmentDist2(px, project(seg[0]), project(seg[1])) : segmentDist2(px, at(k), at(k + 1));
        if (d <= bestD && pickable(i) && seen(k) && seen(k + 1)) [best, bestD] = [i, d];
      }
    });
    return best;
  }
  t.edges.forEach(([a, b], i) => {
    // Under the view's cut, the edge's kept segment is what can be reached.
    const seg = cut ? cut.segment(a, b) : null;
    if (cut && !seg) return;
    const d = seg ? segmentDist2(px, project(seg[0]), project(seg[1])) : segmentDist2(px, at(a), at(b));
    if (d <= bestD && pickable(i) && seen(a) && seen(b)) [best, bestD] = [i, d];
  });
  return best;
}

/**
 * The elements inside a screen box [x0, y0, x1, y1] (either corner first), ascending: points inside and visible; edges
 * with both ends so; faces with a stored face or a drawn triangle whose centre is inside and whose corners are all
 * visible (a face on the far side of a hull has corners hidden, though it may share the silhouette's), whole. The box is tested first and
 * `visible` asked only about what is inside it.
 *
 * `visibleFace`, when the view can give it (its drawn-face id buffer), replaces the faces rule with Blender's own in
 * solid shading: a face is taken when any pixel of any of its triangles is drawn inside the box. The caller reads the buffer within the
 * box, so the box itself isn't tested again here.
 *
 * On a body a line needs every place it is drawn through inside and to be in sight (lineInSight), and an area its middle, on its own skin: few areas of
 * a round body have all their corners on this side. `visible` and `cut` go by drawnPlaces' numbers.
 */
export function inBox(
  mode: ElementMode,
  t: Topology,
  box: readonly [number, number, number, number],
  project: (p: api.Vec3) => readonly [number, number],
  visible: (point: number) => boolean,
  visibleFace?: (face: number) => boolean,
  cut: KeptCut | null = null,
  facing = false,
): number[] {
  const [x0, x1] = box[0] <= box[2] ? [box[0], box[2]] : [box[2], box[0]];
  const [y0, y1] = box[1] <= box[3] ? [box[1], box[3]] : [box[3], box[1]];
  const inside = (s: readonly [number, number]): boolean => s[0] >= x0 && s[0] <= x1 && s[1] >= y0 && s[1] <= y1;
  const ok = new Map<number, boolean>();
  const pointIn = (i: number): boolean => {
    let v = ok.get(i);
    if (v === undefined) ok.set(i, (v = inside(project(t.points[i]!)) && visible(i)));
    return v;
  };
  if (mode === 'points') return t.points.flatMap((_, i) => (pointIn(i) ? [i] : []));
  const drawn = drawnPlaces(t);
  if (drawn && mode === 'edges') {
    return t.edges.flatMap((_, e) => {
      let some = false;
      for (let k = drawn.from[e]!; k + 1 < drawn.from[e + 1]!; k++) {
        const seg = cut ? cut.segment(k, k + 1) : ([drawn.points[k]!, drawn.points[k + 1]!] as const);
        if (!seg) continue;
        if (!inside(project(seg[0])) || !inside(project(seg[1]))) return [];
        some = true;
      }
      return some && lineInSight(drawn, e, visible) ? [e] : [];
    });
  }
  if (drawn && !visibleFace) {
    return t.faces.flatMap((c, f) => {
      const i = drawn.middles + f;
      const middle = !cut || cut.kept(i) ? drawn.points[i]! : cut.centre(c);
      return middle && inside(project(middle)) && visible(i) ? [f] : [];
    });
  }
  if (mode === 'edges' && cut) {
    // Under the view's cut, the edge's kept segment must lie in the box.
    return t.edges.flatMap(([a, b], i) => {
      const seg = cut.segment(a, b);
      return seg && inside(project(seg[0])) && inside(project(seg[1])) && visible(a) && visible(b) ? [i] : [];
    });
  }
  if (mode === 'edges') return t.edges.flatMap(([a, b], i) => (pointIn(a) && pointIn(b) ? [i] : []));
  const out = new Set<number>();
  const shown = new Map<number, boolean>();
  const seen = (i: number): boolean => {
    let v = shown.get(i);
    if (v === undefined) shown.set(i, (v = visible(i)));
    return v;
  };
  /** Whether a polygon's middle is in the box and its corners in sight; under the view's cut, the middle of its kept part. */
  const boxed = (c: readonly number[]): boolean => {
    const sum = (k: number): number => c.reduce((s, p) => s + t.points[p]![k]!, 0) / c.length;
    const mid = cut ? cut.centre(c) : ([sum(0), sum(1), sum(2)] as api.Vec3);
    // A corner the cut takes counts as seen (pastCut), so in solid a face with one must turn toward the eye itself, or a
    // side face with one corner in sight came along.
    if (facing && cut && !c.every((p) => cut.kept(p)) && !turnedToEye(c.map((p) => project(t.points[p]!)))) return false;
    return mid !== null && inside(project(mid)) && c.every(seen);
  };
  t.faces.forEach((c, f) => {
    if (!c.length || out.has(f)) return;
    if (visibleFace) {
      if (!visibleFace(f)) return;
    } else if (!boxed(c) && !(t.corners[f] ?? []).some(boxed)) {
      return;
    }
    for (const g of storedOfFace(t, f)) out.add(g);
  });
  return [...out].sort((a, b) => a - b);
}

/**
 * Whether a face with corners `at` on screen (x right, y down) shows its front, and not edge on: stored corners go
 * clockwise seen from outside, so their signed area here is above 0.
 */
function turnedToEye(at: readonly (readonly [number, number])[]): boolean {
  return at.reduce((sum, [x, y], i) => sum + x * at[(i + 1) % at.length]![1] - at[(i + 1) % at.length]![0] * y, 0) > 1;
}

/**
 * What the view's cut (the floor view, height cut and clipping box) leaves drawn of a mesh: whether it keeps point `i`,
 * the kept part of the segment from point a to b, and the middle of the kept part of a face with corners `c` (each
 * null when the cut takes all of it).
 */
export interface KeptCut {
  kept(point: number): boolean;
  segment(a: number, b: number): readonly [api.Vec3, api.Vec3] | null;
  centre(corners: readonly number[]): api.Vec3 | null;
}

/** A plane as three.js keeps one (n·p + c ≥ 0 is kept), as ShipScene.clipPlanes gives them. */
interface CutPlane {
  readonly normal: { readonly x: number; readonly y: number; readonly z: number };
  readonly constant: number;
}

/** KeptCut for topology `t` under `planes`, its points in the world's space as the view draws them. */
export function keptCut(t: Welded, planes: readonly CutPlane[]): KeptCut {
  const d = (pl: CutPlane, p: readonly number[]): number => pl.normal.x * p[0]! + pl.normal.y * p[1]! + pl.normal.z * p[2]! + pl.constant;
  const memo = new Map<number, boolean>();
  const kept = (i: number): boolean => {
    let v = memo.get(i);
    if (v === undefined) memo.set(i, (v = planes.every((pl) => d(pl, t.points[i]!) >= 0)));
    return v;
  };
  return {
    kept,
    segment: (a, b) => {
      const p = t.points[a]!, q = t.points[b]!;
      let t0 = 0, t1 = 1;
      for (const pl of planes) {
        const da = d(pl, p), db = d(pl, q);
        if (da < 0 && db < 0) return null;
        if (da < 0) t0 = Math.max(t0, da / (da - db));
        else if (db < 0) t1 = Math.min(t1, da / (da - db));
        if (t0 > t1) return null;
      }
      const at = (f: number): api.Vec3 => [p[0]! + f * (q[0]! - p[0]!), p[1]! + f * (q[1]! - p[1]!), p[2]! + f * (q[2]! - p[2]!)];
      return [at(t0), at(t1)];
    },
    centre: (c) => {
      // The face clipped to each plane in turn (Sutherland-Hodgman), then the middle of what is left.
      let poly: (readonly number[])[] = c.map((i) => t.points[i]!);
      for (const pl of planes) {
        const out: (readonly number[])[] = [];
        poly.forEach((p, i) => {
          const q = poly[(i + 1) % poly.length]!;
          const dp = d(pl, p), dq = d(pl, q);
          if (dp >= 0) out.push(p);
          if ((dp >= 0) !== (dq >= 0)) {
            const f = dp / (dp - dq);
            out.push([0, 1, 2].map((k) => p[k]! + f * (q[k]! - p[k]!)));
          }
        });
        poly = out;
        if (!poly.length) return null;
      }
      const mid = (k: number): number => poly.reduce((s, p) => s + p[k]!, 0) / poly.length;
      return [mid(0), mid(1), mid(2)];
    },
  };
}
