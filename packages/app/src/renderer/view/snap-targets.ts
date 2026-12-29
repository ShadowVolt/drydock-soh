// SPDX-License-Identifier: MIT
// What a pointer in the view snaps to: the points, edges and faces of the parts in sight, nearest on screen first. A move of parts
// or of picked elements (view-pane.ts) and the knife (model/knife-tool.ts) ask the same finder. Rooms have a snapper of their own
// (interior/snaps.ts). DETAIL.md, "Snapping", has the rules.
//
// A large ship: each part's places on screen are worked out once the pointer first comes near it and kept in a grid of cells,
// so a move of the pointer looks at a few cells; the depth is drawn once. Both are kept until the view changes.
//
// Prior art: Blender's Snapping (Snap Target Vertex, Edge, Face; Snap With Closest).
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import type { Topology, Welded } from '../../shared/packed-topology';
import { drawnPlaces, type DrawnPlaces } from '../model/body/body-topology';
import { hiddenElements, insideFace, topologyOfPart, type HiddenElements } from '../model/edit-selection';
import { boxNearPointer } from '../model/measure-tool';
import { VIEW_COLOURS } from '../theme';
import { depthPicture, projector, type DepthPicture } from './depth-pass';
import { partHit, type LandingView } from './landing';
import { canSnapGeometry, partCapabilities } from './part-capabilities';
import { rowOf } from './part-rows';
import type { SnapTo } from './transform-choices';

export { ontoLock } from './transform';

type Px = readonly [number, number];

/** How near the pointer a target has to be drawn, in CSS pixels. */
export const SNAP_PX = 12;

/** What geometry a pointer can snap to: a header choice (SnapTo) but the grid. */
export type SnapKind = Exclude<SnapTo, 'grid'>;

/** A target found. */
export interface SnapHit {
  kind: SnapKind;
  /** Its place, the target's own coordinates (a point's to the bit). */
  at: api.Vec3;
  /** Where that is on screen. */
  px: Px;
  part: number;
  /** What it is on, by the part's welded view (Topology): the point; the edge and how far along from its first point; the face's number. */
  on: { point: number } | { edge: number; along: number } | { face: number };
}

/** What moves, and so is no target: whole parts, or points of one part (with their mirrored half, where live symmetry moves it). */
export type SnapMoving = { parts: ReadonlySet<number> } | { part: number; points: ReadonlySet<number> } | null;

export interface SnapOptions {
  /** The view as it is now: read again at each `find`, so a turned camera or a changed cut counts. */
  view(): LandingView;
  moving: SnapMoving;
  /** Only this part's elements count, and other parts still hide them (the knife's). Left out, every part in sight. */
  only?: number;
  /** The stored faces edit mode hides, with the part they are of: neither they nor what only they use is a target. */
  hidden?(): { part: number; faces: readonly number[] } | null;
  /**
   * The body that part `id` keeps, while edit mode is on it: its points and lines are the targets then, not those of the small faces its curves are divided into.
   * `moving` and `hidden` go by it too: `moving.points` by drawnPlaces' numbers, `hidden.faces` by its areas.
   */
  body?(id: number): Topology | null;
}

/** The targets' cells, in pixels: at least 2 SNAP_PX, so a pointer looks at four cells at most. */
const CELL_PX = 32;
/** What lies nearer the eye than this, in feet along the view, has no place on screen. */
const NEAR_FT = 1e-3;

/** A target near the pointer, before anything is known of its being in sight. */
export interface Near {
  hit: SnapHit;
  /** From the pointer, in pixels; an edge's from its nearest place, whichever place of it is taken. */
  far: number;
  /** How far along the view, in feet. */
  along: number;
}

/** A part's points and edges by where they are on screen, for one placing of the camera. No DOM. */
export class ScreenField {
  /** By point: x, y and how far along the view. */
  private readonly at: Float64Array;
  private readonly pointCells = new Map<number, number[]>();
  private readonly edgeCells = new Map<number, number[]>();
  private readonly wide: number;

  /** `flat`: an orthographic view. */
  constructor(
    private readonly part: number,
    private readonly t: Welded,
    private readonly project: (p: api.Vec3) => readonly [number, number, number],
    private readonly size: Px,
    private readonly flat: boolean,
    skip: { point(i: number): boolean; edge(i: number): boolean },
  ) {
    this.wide = Math.floor((size[0] + 2 * SNAP_PX) / CELL_PX) + 1;
    this.at = new Float64Array(3 * t.points.length);
    t.points.forEach((p, i) => {
      const s = project(p);
      this.at.set(s, 3 * i);
      if (s[2] > NEAR_FT && this.onScreen(s[0], s[1]) && !skip.point(i)) put(this.pointCells, this.cell(s[0], s[1]), i);
    });
    t.edges.forEach((_, e) => {
      if (!skip.edge(e)) this.lay(e);
    });
  }

  private onScreen(x: number, y: number): boolean {
    return x >= -SNAP_PX && y >= -SNAP_PX && x <= this.size[0] + SNAP_PX && y <= this.size[1] + SNAP_PX;
  }

  private cell(x: number, y: number): number {
    return Math.floor((y + SNAP_PX) / CELL_PX) * this.wide + Math.floor((x + SNAP_PX) / CELL_PX);
  }

  /** Edge `e` on screen, cut off at the eye: its two ends there, each with its share of the edge and its depth; null behind the eye. */
  private drawn(e: number): { a: readonly [number, number]; b: readonly [number, number]; from: number; to: number; wa: number; wb: number } | null {
    const [i, j] = this.t.edges[e]!;
    const [za, zb] = [this.at[3 * i + 2]!, this.at[3 * j + 2]!];
    if (!(za > NEAR_FT) && !(zb > NEAR_FT)) return null;
    let [from, to] = [0, 1];
    let a: ArrayLike<number> = this.at.subarray(3 * i, 3 * i + 3);
    let b: ArrayLike<number> = this.at.subarray(3 * j, 3 * j + 3);
    if (!(za > NEAR_FT)) a = this.project(this.along(e, (from = (2 * NEAR_FT - za) / (zb - za))));
    if (!(zb > NEAR_FT)) b = this.project(this.along(e, (to = (2 * NEAR_FT - za) / (zb - za))));
    return { a: [a[0]!, a[1]!], b: [b[0]!, b[1]!], from, to, wa: this.flat ? 1 : a[2]!, wb: this.flat ? 1 : b[2]! };
  }

  /** The place a share `k` of the way along edge `e`; its ends exactly their points. */
  private along(e: number, k: number): api.Vec3 {
    const [i, j] = this.t.edges[e]!;
    const [p, q] = [this.t.points[i]!, this.t.points[j]!];
    if (k === 1) return [q[0]!, q[1]!, q[2]!];
    return [p[0]! + k * (q[0]! - p[0]!), p[1]! + k * (q[1]! - p[1]!), p[2]! + k * (q[2]! - p[2]!)];
  }

  /** Puts edge `e` in each cell its line crosses. */
  private lay(e: number): void {
    const s = this.drawn(e);
    const kept = s && clipped(s.a, s.b, [-SNAP_PX, -SNAP_PX], [this.size[0] + SNAP_PX, this.size[1] + SNAP_PX]);
    if (!kept) return;
    let [[x0, y0], [x1, y1]] = kept;
    if (x1 < x0) [x0, y0, x1, y1] = [x1, y1, x0, y0];
    const column = (x: number): number => Math.floor((x + SNAP_PX) / CELL_PX);
    const yAt = (x: number): number => (x1 === x0 ? y0 : y0 + ((x - x0) * (y1 - y0)) / (x1 - x0));
    for (let c = column(x0); c <= column(x1); c++) {
      const left = Math.max(x0, c * CELL_PX - SNAP_PX);
      const right = Math.min(x1, (c + 1) * CELL_PX - SNAP_PX);
      const ys = x1 === x0 ? [y0, y1] : [yAt(left), yAt(right)];
      for (let r = column(Math.min(...ys)); r <= column(Math.max(...ys)); r++) put(this.edgeCells, r * this.wide + c, e);
    }
  }

  /** What is within SNAP_PX of `px`, of `kinds`. `leave`: the points that move; an edge with one of them moves too. */
  near(px: Px, kinds: ReadonlySet<SnapKind>, leave: ReadonlySet<number> | null, middle = false): Near[] {
    const out: Near[] = [];
    const points = new Set<number>();
    const edges = new Set<number>();
    for (const y of new Set([px[1] - SNAP_PX, px[1] + SNAP_PX].map((v) => Math.floor((v + SNAP_PX) / CELL_PX)))) {
      for (const x of new Set([px[0] - SNAP_PX, px[0] + SNAP_PX].map((v) => Math.floor((v + SNAP_PX) / CELL_PX)))) {
        if (x < 0 || y < 0 || x >= this.wide) continue;
        const c = y * this.wide + x;
        if (kinds.has('point')) this.pointCells.get(c)?.forEach((i) => points.add(i));
        if (kinds.has('edge')) this.edgeCells.get(c)?.forEach((e) => edges.add(e));
      }
    }
    for (const i of points) {
      const [x, y, along] = [this.at[3 * i]!, this.at[3 * i + 1]!, this.at[3 * i + 2]!];
      const far = Math.hypot(x - px[0], y - px[1]);
      if (far > SNAP_PX || leave?.has(i)) continue;
      const p = this.t.points[i]!;
      out.push({ hit: { kind: 'point', at: [p[0]!, p[1]!, p[2]!], px: [x, y], part: this.part, on: { point: i } }, far, along });
    }
    for (const e of edges) {
      const [i, j] = this.t.edges[e]!;
      const s = leave?.has(i) || leave?.has(j) ? null : this.drawn(e);
      if (!s) continue;
      const [ex, ey] = [s.b[0] - s.a[0], s.b[1] - s.a[1]];
      const l2 = ex * ex + ey * ey;
      const k = l2 === 0 ? 0 : Math.min(1, Math.max(0, ((px[0] - s.a[0]) * ex + (px[1] - s.a[1]) * ey) / l2));
      const far = Math.hypot(s.a[0] + k * ex - px[0], s.a[1] + k * ey - px[1]);
      if (far > SNAP_PX) continue;
      // Half of what is drawn isn't half of the edge: in perspective the nearer half is drawn longer.
      const share = middle ? 0.5 : s.from + ((k * s.wa) / (k * s.wa + (1 - k) * s.wb)) * (s.to - s.from);
      const at = this.along(e, share);
      const [x, y, along] = this.project(at);
      if (!(along > NEAR_FT)) continue;
      out.push({ hit: { kind: 'edge', at, px: [x, y], part: this.part, on: { edge: e, along: share } }, far, along });
    }
    return out;
  }
}

function put(cells: Map<number, number[]>, cell: number, i: number): void {
  const l = cells.get(cell);
  if (l) l.push(i);
  else cells.set(cell, [i]);
}

/** The piece of a line within a box, both by corners; null outside it (Liang and Barsky 1984). */
function clipped(a: Px, b: Px, min: Px, max: Px): [[number, number], [number, number]] | null {
  let [t0, t1] = [0, 1];
  for (const k of [0, 1] as const) {
    const d = b[k] - a[k];
    for (const [p, q] of [[-d, a[k] - min[k]], [d, max[k] - a[k]]] as const) {
      if (p === 0) {
        if (q < 0) return null;
      } else if (p < 0) t0 = Math.max(t0, q / p);
      else t1 = Math.min(t1, q / p);
    }
  }
  if (!(t0 <= t1)) return null;
  const at = (t: number): [number, number] => [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
  return [at(t0), at(t1)];
}

/**
 * Of `found`, the one to snap to: a point before an edge, then the nearest on screen, and of those drawn in one place the
 * nearest to the eye; the first of them in sight. `inSight` is asked by place in `found`, and no more than it takes.
 */
export function chooseTarget(found: readonly Near[], inSight: (i: number) => boolean): SnapHit | null {
  const rank = (n: Near): number => (n.hit.kind === 'point' ? 0 : 1);
  // By half pixels, so that corners behind one another count as one place.
  const order = found.map((n, i) => ({ i, n, far: Math.round(2 * n.far) })).sort((a, b) => rank(a.n) - rank(b.n) || a.far - b.far || a.n.along - b.n.along);
  return order.find((x) => inSight(x.i))?.n.hit ?? null;
}

/** A part's targets. `lines`: of a body, by edge of the field the line it is a stretch of and how far along that it begins and ends. */
interface PartField {
  readonly t: Topology;
  readonly hidden: HiddenElements | null;
  readonly field: ScreenField;
  readonly lines?: readonly { readonly line: number; readonly from: number; readonly to: number }[];
}

/** A body's points and the stretches its lines are drawn in, as a welded view for a ScreenField: the points first, under their own numbers. */
function stretchesOf(t: Topology, d: DrawnPlaces): { t: Welded; lines: { line: number; from: number; to: number }[] } {
  const edges: [number, number][] = [];
  const lines: { line: number; from: number; to: number }[] = [];
  t.edges.forEach((_, line) => {
    const [a, n] = [d.from[line]!, d.from[line + 1]! - d.from[line]! - 1];
    for (let k = 0; k < n; k++) {
      edges.push([a + k, a + k + 1]);
      lines.push({ line, from: k / n, to: (k + 1) / n });
    }
  });
  return { t: { points: d.points, edges, faces: [], corners: [] }, lines };
}

/** A target on a stretch of a body's line, named by the line and the share of its stretches that lies before it. `middle`: how a place is drawn, for the middle of the whole line. */
function onLine(n: Near, p: PartField, middle: Placed['project'] | null): Near {
  if (!('edge' in n.hit.on)) return n;
  const { line, from, to } = p.lines![n.hit.on.edge]!;
  if (!middle) return { ...n, hit: { ...n.hit, on: { edge: line, along: from + n.hit.on.along * (to - from) } } };
  const c = p.t.curves![line]!;
  const half = (c.length - 1) / 2;
  const [a, b] = [c[Math.floor(half)]!, c[Math.ceil(half)]!];
  const at: api.Vec3 = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2, (a[2] + b[2]) / 2];
  const [x, y, along] = middle(at);
  return { ...n, hit: { ...n.hit, at, px: [x, y], on: { edge: line, along: 0.5 } }, along };
}

/** The view for which places on screen hold: the camera, the canvas, the design, the cut and what is hidden. */
interface Placed {
  key: string;
  design: api.Design;
  project: (p: api.Vec3) => [number, number, number];
  flat: boolean;
  /** Each part looked at: its welded view and field, or null for one with no targets. */
  parts: Map<number, PartField | null>;
  /** The parts with targets, each with its box; made at the first find. */
  boxes: { id: number; box: { min: api.Vec3; max: api.Vec3 } }[] | null;
  depth: DepthPicture | null;
  /** The stored faces that move, by facesMoving; undefined until asked. */
  moved: { part: number; faces: ReadonlySet<number> } | null | undefined;
}

/**
 * The targets of one session: made when it starts, disposed when it ends. It keeps one depth picture without what moves, and the
 * targets' places on screen in a grid of cells; both are made again only when the camera or the canvas size changed.
 */
export class SnapTargets {
  private placed: Placed | null = null;
  private moving: SnapMoving;

  constructor(readonly o: SnapOptions) {
    this.moving = o.moving;
  }

  /** From here on `moving` is what moves (a proportional move's reach changed). The same one again changes nothing. */
  leave(moving: SnapMoving): void {
    if (moving === this.moving) return;
    this.moving = moving;
    if (this.placed) [this.placed.depth, this.placed.moved] = [null, undefined];
  }

  /**
   * The target for a pointer at `px`, of `kinds`: a point within SNAP_PX before an edge within it before the face under the
   * pointer; of one kind the nearest on screen. Only what is in sight. `middle`: an edge is taken at its middle (the knife's Shift).
   */
  find(px: Px, kinds: ReadonlySet<SnapKind>, how: { middle?: boolean } = {}): SnapHit | null {
    const v = this.o.view();
    const at = this.place(v);
    const found = kinds.has('point') || kinds.has('edge') ? this.nearby(v, at, px, kinds, how.middle === true) : [];
    if (found.length) {
      const seen = this.inSight(v, at, found);
      const hit = chooseTarget(found, seen);
      if (hit) return hit;
    }
    return kinds.has('face') ? this.face(v, at, px) : null;
  }

  private place(v: LandingView): Placed {
    const camera = v.viewport.placedCamera();
    const size = v.viewport.cssSize;
    const planes = v.scene.clipPlanes().flatMap((p) => [...p.normal.toArray(), p.constant]);
    const hidden = this.o.hidden?.();
    const key = [...camera.matrixWorldInverse.elements, ...camera.projectionMatrix.elements, ...size, ...planes, 'skip', ...v.skip, 'hidden', hidden?.part, ...(hidden?.faces ?? [])].join();
    if (this.placed?.key !== key || this.placed.design !== v.design) {
      this.placed = { key, design: v.design, project: projector(camera, size), flat: 'isOrthographicCamera' in camera && camera.isOrthographicCamera === true, parts: new Map(), boxes: null, depth: null, moved: undefined };
    }
    return this.placed;
  }

  private movingPart(id: number): boolean {
    return this.moving !== null && 'parts' in this.moving && this.moving.parts.has(id);
  }

  /** The points of part `id` that move. */
  private leaving(id: number): ReadonlySet<number> | null {
    return this.moving && 'points' in this.moving && this.moving.part === id ? this.moving.points : null;
  }

  /** Part `id`'s places on screen, worked out when the pointer first comes near it. */
  private partAt(v: LandingView, at: Placed, id: number): PartField | null {
    let p = at.parts.get(id);
    if (p === undefined) {
      const row = rowOf(v.design, id);
      const raw = api.getPart(v.design, id)?.faces;
      const faces = (raw?.length ? raw : row && partCapabilities(row.type).isStateEditable ? api.facesOf(v.design, id) : raw) as readonly api.Face[] | undefined;
      const body = this.o.body?.(id) ?? null;
      const drawn = body && drawnPlaces(body);
      if (!faces?.length) p = null;
      else if (body && drawn) {
        const off = this.o.hidden?.();
        const hidden = off?.part === id ? hiddenElements(body, off.faces) : null;
        const { t, lines } = stretchesOf(body, drawn);
        const field = new ScreenField(id, t, at.project, v.viewport.cssSize, at.flat, { point: (i) => i >= body.points.length || hidden?.points[i] === 1, edge: (e) => hidden?.edges[lines[e]!.line] === 1 });
        p = { t: body, hidden, field, lines };
      }
      else {
        const t = topologyOfPart(v.design, id, faces);
        const off = this.o.hidden?.();
        const hidden = off?.part === id ? hiddenElements(t, off.faces) : null;
        const field = new ScreenField(id, t, at.project, v.viewport.cssSize, at.flat, { point: (i) => insideFace(t, i) || hidden?.points[i] === 1, edge: (e) => hidden?.edges[e] === 1 });
        p = { t, hidden, field };
      }
      at.parts.set(id, p);
    }
    return p;
  }

  /** The points and edges near the pointer, in sight or not. */
  private nearby(v: LandingView, at: Placed, px: Px, kinds: ReadonlySet<SnapKind>, middle: boolean): Near[] {
    const { scene } = v;
    at.boxes ??= [...scene.boxesOf(scene.ids().filter((id) => {
      if ((this.o.only !== undefined && id !== this.o.only) || v.skip.has(id) || this.movingPart(id) || scene.gameSide(id) !== null) return false;
      const row = rowOf(v.design, id);
      return row !== null && canSnapGeometry(row.type);
    }))].map(([id, box]) => ({ id, box }));
    return at.boxes.flatMap(({ id, box }) => {
      if (!boxNearPointer(box, at.project as unknown as (p: api.Vec3) => Px, (p) => at.project(p)[2] > 0, px)) return [];
      const p = this.partAt(v, at, id);
      return (p?.field.near(px, kinds, this.leaving(id), middle) ?? []).map((n) => (p?.lines ? onLine(n, p, middle ? at.project : null) : n));
    });
  }

  /** Whether each of `found` is in sight, by the session's depth picture. Without WebGL all are. */
  private inSight(v: LandingView, at: Placed, found: readonly Near[]): (i: number) => boolean {
    const { gl } = v.viewport;
    if (!gl) return () => true;
    at.depth ??= depthPicture(gl, v.scene, v.viewport.placedCamera(), v.viewport.cssSize, {
      parts: v.scene.ids().filter((id) => !this.movingPart(id) && v.scene.gameSide(id) === null),
      clip: v.scene.clipPlanes(),
      without: this.facesMoving(v, at),
    });
    return at.depth.sight(found.map((n) => n.hit.at));
  }

  /** The stored faces a point of the edited part moves with it: they hide nothing. */
  private facesMoving(v: LandingView, at: Placed): { part: number; faces: ReadonlySet<number> } | null {
    if (at.moved === undefined) at.moved = this.findMoving(v, at);
    return at.moved;
  }

  private findMoving(v: LandingView, at: Placed): { part: number; faces: ReadonlySet<number> } | null {
    const m = this.moving;
    const t = m && 'points' in m ? this.partAt(v, at, m.part)?.t : undefined;
    if (!m || !('points' in m) || !t) return null;
    // A whole face moves with any of its points: a face of several stored ones folds or turns as one.
    const moved = new Set<number>();
    t.faces.forEach((c, f) => {
      if (c.some((p) => m.points.has(p))) moved.add(t.face[f]!);
    });
    return { part: m.part, faces: new Set(t.face.flatMap((n, f) => (moved.has(n) ? (t.areas ? (t.stored?.[f] ?? []) : [f]) : []))) };
  }

  /** The face under the pointer that stays, and where the pointer's ray meets it. */
  private face(v: LandingView, at: Placed, px: Px): SnapHit | null {
    const skip = this.moving && 'parts' in this.moving ? new Set([...v.skip, ...this.moving.parts]) : v.skip;
    const moving = this.facesMoving(v, at);
    const hit = partHit(v.scene, v.viewport.ray(px), skip, moving ? (part, face) => part === moving.part && moving.faces.has(face) : undefined);
    if (!hit || (this.o.only !== undefined && hit.part !== this.o.only)) return null;
    return { kind: 'face', at: hit.point, px: [px[0], px[1]], part: hit.part, on: { face: hit.face } };
  }

  dispose(): void {
    this.placed = null;
  }
}

/** The mark's width on screen, in CSS pixels, and how finely its picture is drawn. */
const MARK_PX = 18;
const MARK_TEXELS = 36;
/** Over everything the view draws, the lock lines and the handles too. */
const MARK_ORDER = 12;

/** How far a place is from the middle of each kind's shape: a square on a point, a diamond on an edge, a ring on a face. */
const SHAPES: Readonly<Record<SnapKind, (x: number, y: number) => number>> = {
  point: (x, y) => Math.max(Math.abs(x), Math.abs(y)) * 1.15,
  edge: (x, y) => Math.abs(x) + Math.abs(y),
  face: (x, y) => Math.hypot(x, y),
};

/** A kind's outline, white with a dark edge on both sides, so that it reads on a light hull and on a dark one. */
function markPicture(kind: SnapKind): THREE.DataTexture {
  const n = MARK_TEXELS;
  const data = new Uint8Array(4 * n * n);
  for (let y = 0; y < n; y++) {
    for (let x = 0; x < n; x++) {
      const off = Math.abs(SHAPES[kind](((x + 0.5) / n) * 2 - 1, ((y + 0.5) / n) * 2 - 1) - 0.76);
      const light = off < 0.12 ? 255 : 0;
      data.set([light, light, light, off < 0.22 ? 255 : 0], 4 * (y * n + x));
    }
  }
  const t = new THREE.DataTexture(data, n, n);
  t.needsUpdate = true;
  return t;
}

/** The mark on the target, a shape for each kind, drawn over everything (render order 12, over the lock lines). One a view, for moves and the knife. */
export class SnapMark {
  private readonly marks = new Map<SnapKind, THREE.Points<THREE.BufferGeometry, THREE.PointsMaterial>>();

  constructor(readonly group: THREE.Group) {}

  /** Null takes it away. */
  show(hit: SnapHit | null): void {
    for (const [kind, m] of this.marks) m.visible = kind === hit?.kind;
    if (!hit) return;
    let m = this.marks.get(hit.kind);
    if (!m) {
      const g = new THREE.BufferGeometry();
      g.setAttribute('position', new THREE.BufferAttribute(new Float32Array(3), 3));
      m = new THREE.Points(g, new THREE.PointsMaterial({ color: VIEW_COLOURS.pointActive, map: markPicture(hit.kind), size: MARK_PX, sizeAttenuation: false, depthTest: false, depthWrite: false, transparent: true }));
      m.name = `snap mark, ${hit.kind}`;
      m.renderOrder = MARK_ORDER;
      m.frustumCulled = false;
      m.raycast = () => undefined;
      this.marks.set(hit.kind, m);
      this.group.add(m);
    }
    m.position.set(hit.at[0], hit.at[1], hit.at[2]);
  }

  dispose(): void {
    for (const m of this.marks.values()) {
      m.removeFromParent();
      m.geometry.dispose();
      m.material.map?.dispose();
      m.material.dispose();
    }
    this.marks.clear();
  }
}
