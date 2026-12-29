// SPDX-License-Identifier: MIT
// The handle of what is picked. With faces picked and no tool open it is a thick amber arrow straight out of them, beside the arrows of Move: a drag on it is Push-pull, on a
// part with a net and on one without. While Push-pull, Inset or Bevel is open it is that tool's: the arrow, or a white dot on the rim or the edge that is dragged across it.
//
// - **It is drawn where a drag goes.** The value follows the pointer along the handle as it is on the screen (hull-tools.ts ValueDrag). Where the arrow points at the eye it
//   can't be drawn out of the faces: then it stands upright over a ring, and up is out.
// - **It stands clear of Move's arrow.** Where the two run the same way on the screen it begins past the other's tip, so that each can be had.
// - **A drag on the arrow opens Push-pull and is its drag from then on,** by the same way as one with the tool already open (ToolPointer): the number at the pointer, the shape
//   as it will be, the step when it is let go. A click on it opens Push-pull at rest.
//
// The view has one number at the pointer, and it is here (`number`).
//
// Prior art: Blender's Extrude Region gizmo (an arrow along the mean normal of the picked faces, its result left open to change in the redo panel).
import * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import type { HullToolOp } from '../../shared/hull-tool-list';
import { actionFor, type Binding } from '../../shared/keys';
import type { Topology } from '../../shared/packed-topology';
import { TEXT } from '../../shared/text';
import { edgesOfFace, onePerFace, pointsOfFace, wholeFaces } from '../model/edit-selection';
import { ValueDrag, type DragFrame, type HandlePress } from '../model/hull-tools';
import { otherButtonHeld, selectButton } from '../mouse-map';
import { VIEW_COLOURS } from '../theme';
import { DragNumber } from './drag-number';
import { EVEN_PX, HANDLE_PX, toSegment } from './handles';
import { isClick } from './navigation';
import { partCapabilities } from './part-capabilities';
import { rowOf } from './part-rows';
import type { ViewPane } from './view-pane';

type Px = readonly [number, number];
type V = api.Vec3;

/** The arrow out of faces; a dot on the rim of faces; a dot on an edge. */
export type HandleKind = 'pull' | 'rim' | 'edge';
/** Where a handle stands with its value 0, and the unit direction in which the value moves it. */
export interface HandleLine {
  readonly at: V;
  readonly along: V;
}
/** An open tool's handle: which, and its row's value now, in feet. */
export interface ToolHandle {
  readonly kind: HandleKind;
  value(): number;
  /** Before each draw while nothing is dragged: where the handle's tip is drawn, for the number that can be typed there; null while no handle shows. */
  rest?(px: Px | null): void;
}

/** What is picked, as a handle is placed by it. */
export interface HandlePick {
  readonly topology: Topology;
  readonly mode: 'points' | 'edges' | 'faces';
  readonly picked: readonly number[];
  readonly active: number | null;
}
/** What of the view places a handle. */
export interface HandleSight {
  project(p: V): Px;
  feetPerPixelAt(p: V): number;
  basis(): { right: V; up: V; toward: V };
}

// ------------------------------------------------------------------ where a handle stands

const plus = (a: V, b: V, k = 1): V => [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k];
const minus = (a: V, b: V): V => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const dot = (a: V, b: V): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a: V, b: V): V => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const length = (a: V): number => Math.hypot(a[0], a[1], a[2]);
const far = (a: Px, b: Px): number => Math.hypot(a[0] - b[0], a[1] - b[1]);

/** Twice the area of a triangle of a welded view, along its way out: its corners go clockwise seen from there, as the game winds them. */
function wayOut(t: Topology, [a, b, c]: readonly [number, number, number]): V {
  const o = t.points[a]!;
  return cross(minus(t.points[c]!, o), minus(t.points[b]!, o));
}

/** The middle of the picked faces and their mean way out; null where they face all ways alike. */
export function pullLine(p: HandlePick): HandleLine | null {
  const t = p.topology;
  if (p.mode !== 'faces' || !p.picked.length) return null;
  let sum: V = [0, 0, 0];
  let all = 0;
  for (const f of wholeFaces(t, p.picked)) {
    for (const x of t.corners[f]!) {
      const n = wayOut(t, x);
      sum = plus(sum, n);
      all += length(n);
    }
  }
  const l = length(sum);
  if (!(l > 1e-6 * all)) return null;
  const ids = [...new Set(onePerFace(t, p.picked).flatMap((f) => pointsOfFace(t, f)))];
  const at = ids.reduce<V>((m, i) => plus(m, t.points[i]!, 1 / ids.length), [0, 0, 0]);
  return { at, along: [sum[0] / l, sum[1] / l, sum[2] / l] };
}

/** A side of a triangle, from `a` to `b` as that goes round, with its way out. */
interface Side {
  readonly a: number;
  readonly b: number;
  readonly normal: V;
}

/** The middle of the edge between points `a` and `b`, on its curve where it has one. */
function middleOf(t: Topology, a: number, b: number): V {
  const [p, q] = [t.points[a]!, t.points[b]!];
  const straight: V = [(p[0] + q[0]) / 2, (p[1] + q[1]) / 2, (p[2] + q[2]) / 2];
  if (!t.curves) return straight;
  const c = t.curves[t.edges.findIndex(([x, y]) => (x === a && y === b) || (x === b && y === a))];
  if (!c || c.length < 3) return straight;
  const [i, j] = [Math.floor((c.length - 1) / 2), Math.ceil((c.length - 1) / 2)];
  return [(c[i]![0] + c[j]![0]) / 2, (c[i]![1] + c[j]![1]) / 2, (c[i]![2] + c[j]![2]) / 2];
}

/** The side that is seen best with its way into the face: long on the screen, on a face that is turned to the eye, and not drawn short across. */
function bestSide(t: Topology, sides: readonly Side[], s: HandleSight): HandleLine | null {
  const toward = s.basis().toward;
  let best: { line: HandleLine; seen: number } | null = null;
  for (const x of sides) {
    const [p, q] = [t.points[x.a]!, t.points[x.b]!];
    const into = cross(minus(q, p), x.normal);
    const l = length(into);
    if (!(l > 0)) continue;
    const line: HandleLine = { at: middleOf(t, x.a, x.b), along: [into[0] / l, into[1] / l, into[2] / l] };
    const step = 20 * s.feetPerPixelAt(line.at);
    const across = far(s.project(plus(line.at, line.along, step)), s.project(line.at)) / 20;
    const seen = Math.min(400, far(s.project(p), s.project(q))) * across * (dot(x.normal, toward) > 0 ? 1 : 0.1);
    if (!best || seen > best.seen) best = { line, seen };
  }
  return best?.line ?? null;
}

const unitOf = (n: V): V => {
  const l = length(n);
  return l > 0 ? [n[0] / l, n[1] / l, n[2] / l] : n;
};

/** The sides of the triangles of faces `fs`: one that two of them share is there twice, once each way. */
function sidesOf(t: Topology, fs: readonly number[]): Side[] {
  return fs.flatMap((f) =>
    t.corners[f]!.flatMap(([a, b, c]): Side[] => {
      const normal = unitOf(wayOut(t, [a, b, c]));
      return [{ a, b, normal }, { a: b, b: c, normal }, { a: c, b: a, normal }];
    }),
  );
}

const pair = (a: number, b: number): string => (a < b ? `${a},${b}` : `${b},${a}`);

/** The middle of a side of the picked faces' rim, and the way in from there. */
export function rimLine(p: HandlePick, s: HandleSight): HandleLine | null {
  if (p.mode !== 'faces' || !p.picked.length) return null;
  const all = sidesOf(p.topology, wholeFaces(p.topology, p.picked));
  const uses = new Map<string, number>();
  for (const x of all) uses.set(pair(x.a, x.b), (uses.get(pair(x.a, x.b)) ?? 0) + 1);
  return bestSide(p.topology, all.filter((x) => uses.get(pair(x.a, x.b)) === 1), s);
}

/** The middle of the active edge, or of the one that is seen best, and the way from it into one of the two faces beside it. */
export function edgeLine(p: HandlePick, s: HandleSight): HandleLine | null {
  const t = p.topology;
  if (!p.picked.length) return null;
  let edges: readonly number[];
  if (p.mode === 'edges') edges = p.active !== null && p.picked.includes(p.active) ? [p.active] : p.picked;
  else if (p.mode === 'faces') edges = [...new Set(p.picked.flatMap((f) => edgesOfFace(t, f)))];
  else {
    const on = new Set(p.picked);
    edges = t.edges.flatMap(([a, b], i) => (on.has(a) && on.has(b) ? [i] : []));
  }
  const on = new Set(edges.map((e) => pair(t.edges[e]![0], t.edges[e]![1])));
  const ends = new Set(edges.flatMap((e) => [...t.edges[e]!]));
  const beside = t.faces.flatMap((c, f) => (c.some((i) => ends.has(i)) ? [f] : []));
  return bestSide(t, sidesOf(t, beside).filter((x) => on.has(pair(x.a, x.b))), s);
}

const LINES: Readonly<Record<HandleKind, (p: HandlePick, s: HandleSight) => HandleLine | null>> = { pull: (p) => pullLine(p), rim: rimLine, edge: edgeLine };

// ------------------------------------------------------------------ how it is drawn, and what a press takes

/** Where the arrow begins, from the faces' middle; how long it is; and past Move's tip, the gap. In pixels, as all of these. */
const START = 16;
const LONG = 92;
const GAP = 9;
const SHAFT_R = 2.5;
const CONE_LEN = 20;
const CONE_R = 8.5;
/** The dark edge round it, so that it reads on an amber pick and on a light hull. */
const CASE = 1.5;
const DOT_R = 6;
const RING_R = 11;
/** How near the arrow, and the dot's middle, a press takes it. */
const ARROW_HIT = 10;
const DOT_HIT = 12;
/** Drawn shorter than this share of its length, the arrow points at the eye. */
const AT_THE_EYE = 0.25;
/** Two arrows whose ways on the screen are within this of each other (a cosine) lie on one another. */
const SAME_WAY = Math.cos((9 * Math.PI) / 180);
// Over Move's handles, as it is asked first.
const RENDER_ORDER = 7;

/** A handle on the screen: where it stands, and the way it is dragged, a unit; `share`: how long a foot of it is drawn beside a foot across. */
interface Drawn {
  readonly at: V;
  readonly px: Px;
  readonly way: Px;
  readonly share: number;
  /** An arrow that points at the eye, drawn upright. */
  readonly up: boolean;
}

/** Handle `line` with `value` feet on it, as it is drawn. */
export function drawnLine(line: HandleLine, value: number, s: HandleSight, arrow: boolean): Drawn {
  const at = plus(line.at, line.along, value);
  const px = s.project(at);
  const to = s.project(plus(at, line.along, 20 * s.feetPerPixelAt(at)));
  const [x, y] = [to[0] - px[0], to[1] - px[1]];
  const l = Math.hypot(x, y);
  const up = l / 20 < (arrow ? AT_THE_EYE : 0.1);
  return { at, px, way: up ? [0, -1] : [x / l, y / l], share: up ? 1 : l / 20, up };
}

/** What a drag along it measures by (ValueDrag 'along'). */
export function frameOf(d: Drawn, s: HandleSight): DragFrame {
  const pxPerFt = 1 / s.feetPerPixelAt(d.at);
  return { center: d.px, along: d.up ? null : [d.way[0] * d.share * pxPerFt, d.way[1] * d.share * pxPerFt], pxPerFt };
}

/** What the arrow needs of the window besides the view. */
export interface PullDeps {
  /** Where an event's pointer is over the canvas. */
  at(e: MouseEvent): Px;
  /** Opens hull tool `op`, as its key does. */
  open(op: HullToolOp): void;
  keymap(): readonly Binding[];
}

export class PullArrow implements HandlePress {
  readonly group = new THREE.Group();
  /** The number at the pointer, of every handle in the view. */
  readonly number = new DragNumber();
  /** The drag along it that runs, or null. */
  drag: ValueDrag | null = null;
  /** A drag on the arrow has just opened Push-pull, which begins at 0 then and follows it. */
  pulling = false;

  private tool: ToolHandle | null = null;
  private drawn: { readonly d: Drawn; readonly kind: HandleKind; readonly from: number } | null = null;
  private hot = false;
  private stop: (() => void) | null = null;
  /** The handle's line for the pick it was found for. A drag keeps the one it began with, though the camera turns. */
  private line: { readonly of: unknown; readonly picked: unknown; readonly kind: HandleKind; readonly key: string; readonly line: HandleLine | null } | null = null;

  private readonly arrow = new THREE.Group();
  private readonly dot = new THREE.Group();
  private readonly ring: THREE.Mesh;
  private readonly amber = this.mat(VIEW_COLOURS.pointSelected);
  private readonly white = this.mat(VIEW_COLOURS.light);
  private readonly dark = this.mat(VIEW_COLOURS.point);
  private readonly geometries: THREE.BufferGeometry[] = [];

  constructor(
    protected readonly pane: ViewPane,
    private readonly o: PullDeps,
  ) {
    this.group.name = 'pull arrow';
    this.group.visible = false;
    // In pixels, along +Y from where it begins; the group carries the place, the way and the scale. The dark one is a size larger and under it.
    const shaft = LONG - CONE_LEN;
    const under = [
      new THREE.Mesh(this.keep(new THREE.CylinderGeometry(SHAFT_R + CASE, SHAFT_R + CASE, shaft + CASE, 12).translate(0, (shaft - CASE) / 2, 0)), this.dark),
      new THREE.Mesh(this.keep(new THREE.ConeGeometry(CONE_R + 2 * CASE, CONE_LEN + 3 * CASE, 20).translate(0, shaft + CONE_LEN / 2, 0)), this.dark),
    ];
    const over = [
      new THREE.Mesh(this.keep(new THREE.CylinderGeometry(SHAFT_R, SHAFT_R, shaft, 12).translate(0, shaft / 2, 0)), this.amber),
      new THREE.Mesh(this.keep(new THREE.ConeGeometry(CONE_R, CONE_LEN, 20).translate(0, shaft + CONE_LEN / 2, 0)), this.amber),
    ];
    this.arrow.add(...under, ...over);
    // An arrow that comes at the eye, as it is drawn on paper: a ring round the place it comes out of.
    this.ring = new THREE.Mesh(this.keep(new THREE.RingGeometry(RING_R - 2.5, RING_R, 32)), this.amber);
    const rim = new THREE.Mesh(this.keep(new THREE.CircleGeometry(DOT_R + CASE, 24)), this.dark);
    const face = new THREE.Mesh(this.keep(new THREE.CircleGeometry(DOT_R, 24)), this.white);
    this.dot.add(rim, face);
    this.group.add(this.arrow, this.ring, this.dot);
    this.group.traverse((x) => (x.renderOrder = RENDER_ORDER));
    for (const m of [...over, face]) m.renderOrder = RENDER_ORDER + 1;
    pane.element.append(this.number.element);
  }

  // ------------------------------------------------------------ the open tool's side (tool-panel.ts, hull-tools.ts)

  /** From now on it is an open tool's handle, or null: the pick's arrow again. */
  use(h: ToolHandle | null): void {
    this.tool = h;
    this.line = null;
    if (!h) this.drag = null;
  }

  begin(o: { press: Px; start: number; snapFt: number; least?: number }): ValueDrag | null {
    const now = this.look();
    if (!now) return null;
    this.drag = new ValueDrag({ kind: 'along', frame: frameOf(now.d, this.pane.viewport), ...o });
    return this.drag;
  }

  done(): void {
    this.drag = null;
  }

  // ------------------------------------------------------------ where it is

  /** Whether the pick's own arrow shows: faces of a pullable part (list surface or state), one of the tools with handles, and nobody who hides them. */
  private get free(): boolean {
    const { edit } = this.pane;
    if (this.tool || !edit.on || this.pane.handlesOff || edit.selection?.mode !== 'faces') return false;
    if (!['select', 'move', 'rotate', 'scale'].includes(this.pane.activeTool)) return false;
    const row = edit.part === null ? null : rowOf(this.pane.host.design, edit.part);
    return row !== null && partCapabilities(row.type).canPullFace;
  }

  /** The handle as it is now, or null for none. */
  private look(): PullArrow['drawn'] {
    const kind = this.tool?.kind ?? 'pull';
    const s = this.pane.edit.selection;
    if (!s || !this.pane.viewport.webgl || this.pane.busy() || (!this.tool && !this.free)) return null;
    const line = this.lineNow(kind, s);
    if (!line) return null;
    const d = drawnLine(line, this.tool?.value() ?? 0, this.pane.viewport, kind === 'pull');
    return { d, kind, from: kind === 'pull' ? this.clear(d) : 0 };
  }

  private lineNow(kind: HandleKind, s: HandlePick): HandleLine | null {
    const was = this.line;
    const same = was !== null && was.of === s.topology && was.picked === s.picked && was.kind === kind;
    // The arrow goes by the pick alone; a dot is on the side that is seen best, so it is looked for again as the camera turns, but not under the hand.
    const key = kind === 'pull' ? '' : `${this.pane.viewport.basis().toward.map((x) => x.toFixed(2)).join()} ${s.active}`;
    if (same && (this.drag || was.key === key)) return was.line;
    const line = LINES[kind](s, this.pane.viewport);
    this.line = { of: s.topology, picked: s.picked, kind, key, line };
    return line;
  }

  /** How far out the arrow begins: past the tip of an arrow of Move's, or Resize's, that is drawn the same way from the same place. */
  private clear(d: Drawn): number {
    const tool = this.pane.activeTool;
    const at = this.tool || (tool !== 'move' && tool !== 'scale') ? null : this.pane.handlePlace();
    if (!at) return START;
    const v = this.pane.viewport;
    const o = v.project(at.pivot);
    if (far(o, d.px) > START) return START;
    const ft = v.feetPerPixelAt(at.pivot) * HANDLE_PX;
    for (const axis of at.frame) {
      const e = v.project(plus(at.pivot, axis, ft));
      const l = far(e, o);
      if (l < START || ((e[0] - o[0]) * d.way[0] + (e[1] - o[1]) * d.way[1]) / l < SAME_WAY) continue;
      return (tool === 'scale' ? Math.max(l, EVEN_PX) : l) / d.share + GAP;
    }
    return START;
  }

  // ------------------------------------------------------------ what the view asks (view-pane.ts)

  /** Before each draw, with the camera placed: shown where the pick is now, or hidden while faces aren't picked, another tool is open or something is dragged. */
  place(): void {
    this.drawn = this.look();
    this.show(this.drawn?.d.at ?? null, this.line?.line?.along ?? [0, 0, 1]);
    if (this.drag || this.stop) return;
    const now = this.drawn;
    const far = now?.kind === 'pull' ? (now.from + LONG) * now.d.share : 0;
    this.tool?.rest?.(now && [now.d.px[0] + now.d.way[0] * far, now.d.px[1] + now.d.way[1] * far]);
  }

  /** Puts it at `at`, pointing `along`; null hides it. */
  show(at: V | null, along: V): void {
    this.group.visible = at !== null;
    const now = this.drawn;
    if (!at || !now) return;
    const { camera } = this.pane.viewport;
    const pull = now.kind === 'pull';
    this.arrow.visible = pull;
    this.ring.visible = pull && now.d.up;
    this.dot.visible = !pull;
    this.group.position.set(at[0], at[1], at[2]);
    this.group.scale.setScalar(this.pane.viewport.feetPerPixelAt(at));
    // A dot and the ring lie in the screen's plane; the arrow stands along its way, or upright on the screen where that is at the eye.
    this.dot.quaternion.copy(camera.quaternion);
    this.ring.quaternion.copy(camera.quaternion);
    const way = now.d.up ? new THREE.Vector3(0, 1, 0).applyQuaternion(camera.quaternion) : new THREE.Vector3(...along);
    this.arrow.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), way.normalize());
    this.arrow.position.copy(way).multiplyScalar(now.from);
    this.dot.scale.setScalar(this.hot || this.drag ? 1.3 : 1);
    this.amber.color.set(this.hot || this.drag ? VIEW_COLOURS.outlineActive : VIEW_COLOURS.pointSelected);
    this.group.updateMatrixWorld(true);
  }

  /** Whether a press at `px` would take it. */
  hit(px: Px): boolean {
    const now = this.look();
    if (!now) return false;
    const { px: o, way, share } = now.d;
    if (now.kind !== 'pull') return far(px, o) <= DOT_HIT;
    const at = (k: number): Px => [o[0] + way[0] * k * share, o[1] + way[1] * k * share];
    return toSegment(px, at(now.from), at(now.from + LONG)) <= ARROW_HIT || (now.d.up && far(px, o) <= RING_R);
  }

  /** Whether a press at `px` begins a drag here, with no tool open: an open tool's drags come by its own way (ToolPointer). */
  takes(px: Px): boolean {
    return !this.stop && this.free && this.hit(px);
  }

  /** What stands at the pointer over it; null anywhere else. */
  nameAt(px: Px): string | null {
    const T = TEXT.toolPanel.handles;
    if ((!this.tool && !this.free) || !this.hit(px)) return null;
    const kind = this.tool?.kind ?? 'pull';
    return kind === 'rim' ? T.insetDot : kind === 'edge' ? T.bevelDot : this.drawn?.d.up ? T.pullUp : T.pull;
  }

  /** The pointer over `px` with no button held: true when it has to be drawn again. */
  hover(px: Px): boolean {
    const hot = this.hit(px);
    if (hot === this.hot) return false;
    this.hot = hot;
    return true;
  }

  /**
   * A press at `px` of the button that selects, before the view's own handles are asked: true when it was on the arrow. The window has the pointer from then on. Past a
   * click's 3 px Push-pull opens and the drag is its own; let go before that, it opens at rest. Another button or transform.cancel's key (Esc) puts everything back.
   */
  press(px: Px): boolean {
    if (!this.takes(px)) return false;
    const { toolPointer: tool } = this.pane;
    const sel = selectButton(this.o.keymap());
    let moved = false;
    const eat = (e: Event): void => {
      e.preventDefault();
      e.stopPropagation();
    };
    const end = (keep: boolean): void => {
      off();
      if (moved) tool.dragEnded(keep);
      else if (keep) this.o.open('pushPull');
    };
    const move = (e: Event): void => {
      const pe = e as PointerEvent;
      eat(e);
      if (otherButtonHeld(pe.buttons, sel)) return end(false);
      const at = this.o.at(pe);
      if (!moved && isClick(px, at)) return;
      if (!moved) {
        this.pulling = true;
        try {
          this.o.open('pushPull');
        } finally {
          this.pulling = false;
        }
        // It didn't open: the status bar says why.
        if (!this.tool) return end(false);
        moved = true;
      }
      tool.dragged(px, at, { ctrl: pe.ctrlKey || pe.metaKey, shift: pe.shiftKey });
    };
    const down = (e: Event): void => {
      eat(e);
      if ((e as PointerEvent).button !== sel) end(false);
    };
    const up = (e: Event): void => {
      eat(e);
      end((e as PointerEvent).button === sel);
    };
    // The number at the pointer takes the digits (drag-number.ts); Ctrl and Shift come with the next move, and any other key waits for the release.
    const key = (e: Event): void => {
      const k = e as KeyboardEvent;
      if (/^(Control|Shift|Meta)/.test(k.code)) return;
      eat(e);
      const mods = { ctrl: !!(k.ctrlKey || k.metaKey), shift: !!k.shiftKey, alt: !!k.altKey };
      if (actionFor({ code: k.code, ...mods }, ['transform'], this.o.keymap()) === 'transform.cancel') end(false);
    };
    const lost = (): void => end(false);
    const listeners: [string, (e: Event) => void][] = [['pointermove', move], ['pointerdown', down], ['pointerup', up], ['pointercancel', lost], ['blur', lost], ['keydown', key]];
    for (const [t, fn] of listeners) window.addEventListener(t, fn, { capture: true });
    const off = (): void => {
      for (const [t, fn] of listeners) window.removeEventListener(t, fn, { capture: true });
      this.stop = null;
    };
    this.stop = () => end(false);
    return true;
  }

  dispose(): void {
    this.stop?.();
    this.number.dispose();
    this.group.removeFromParent();
    for (const g of this.geometries) g.dispose();
    for (const m of [this.amber, this.white, this.dark]) m.dispose();
  }

  private mat(color: number): THREE.MeshBasicMaterial {
    return new THREE.MeshBasicMaterial({ color, side: THREE.DoubleSide, forceSinglePass: true, transparent: true, depthTest: false, depthWrite: false });
  }

  private keep<G extends THREE.BufferGeometry>(g: G): G {
    this.geometries.push(g);
    return g;
  }
}
