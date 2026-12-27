// SPDX-License-Identifier: MIT
// What is drawn for the thing that is pointed at, picked and held: white for pointing (INK.hot), amber for picked (INK.shape), and on what is picked the
// three marks there are: the arrow on a surface, distinct diamond (bend) and square (stretch) handles where something has a measure to drag, and a ring to twist by on hallway ends. They
// stand where the thing is and never follow the pointer. The outlines of the picked rooms are drawn here too, and moved with a G, R or S that runs.
import * as THREE from 'three';
import { LineMaterial } from 'three/examples/jsm/lines/LineMaterial.js';
import { LineSegments2 } from 'three/examples/jsm/lines/LineSegments2.js';
import { LineSegmentsGeometry } from 'three/examples/jsm/lines/LineSegmentsGeometry.js';
import type * as api from '@drydock-soh/core/api';
import type { InteriorDeps, InteriorDrawing, Px } from '../deps';
import { INK, Sketchpad, cross, minus, placed, plus, pxBetween, size, type Dot, type Stroke } from '../draw';
import { SNAP_PX } from '../snaps';
import type { InteriorChange } from '../state';
import { roomOfGrab, type HeldThing } from './held';
import { loopFaces, outlineOf, recordOf } from './rooms-place';
import { hullHas } from './rooms-session';
import { named } from './under';
import { markFloorHeight } from './ways';

export type MarkKind = 'arrow' | 'dot' | 'ring';
/** A mark that can be pressed: what it is, and which thing it pulls (a Grab's `of`). */
export interface Mark {
  readonly kind: MarkKind;
  readonly of: string;
  /** The thing it pulls, and where the mark stands. */
  readonly grab: api.Grab;
  readonly at: api.Vec3;
  /** The dot at one end of a stretch: which. */
  readonly end?: 0 | 1;
}

/** In pixels: where the arrow begins and how long it is, its head, the ring's least radius, and the lines' width. */
const ARROW_FROM = 6;
const ARROW_PX = 54;
const HEAD_PX = 12;
const RING_PX = 56;
const LINE_PX = 2.5;
/** Half-size in screen pixels of a bend diamond and a wall-stretch square. */
const DIAMOND_PX = 10;
const SQUARE_PX = 8;
/** Core dot size inside diamond/square handles. */
const HANDLE_CORE_PX = 5;
/** A ring is drawn in so many stretches. */
const ROUND = 48;
const FACE_ALPHA = 0.16;
const over = { depthTest: false, depthWrite: false, transparent: true } as const;
/** The things that have an arrow: they are pulled one way. */
const ARROWS: ReadonlySet<api.Held> = new Set<api.Held>(['wall', 'end', 'floor', 'ceiling', 'sill', 'post', 'break']);

/** The middle of a thing, of all the corners of its lines. */
export function middleOf(g: Pick<api.Grab, 'lines' | 'at'>): api.Vec3 {
  const all = g.lines.flat();
  return all.length ? all.reduce<api.Vec3>((m, p) => plus(m, p, 1 / all.length), [0, 0, 0]) : g.at;
}

/** The surface between a wall's foot and its head, or inside a floor's line, as triangles; empty for an edge. */
export function facesOf(g: Pick<api.Grab, 'held' | 'lines'>): readonly api.Vec3[] {
  if (g.held === 'floor' || g.held === 'ceiling') return g.lines.flatMap((l) => loopFaces(l));
  if (g.held !== 'wall' && g.held !== 'end' && g.held !== 'stretch') return [];
  const [foot, head] = g.lines;
  if (!foot || !head || foot.length !== head.length) return g.lines.length === 1 ? loopFaces(foot ?? []) : [];
  return foot.slice(1).flatMap((b, i) => [foot[i]!, b, head[i + 1]!, foot[i]!, head[i + 1]!, head[i]!]);
}

/** Visual shape and color for a dot mark: gold diamond for bend (`middle`), cyan square for wall `stretch`, and `INK.hot` on hover. */
export function dotStyle(m: Pick<Mark, 'grab' | 'end'>, hot: boolean): { readonly shape: 'diamond' | 'square' | 'dot'; readonly color: number } {
  const shape = m.grab.held === 'middle' ? 'diamond' : m.end !== undefined || m.grab.held === 'stretch' ? 'square' : 'dot';
  const base = shape === 'diamond' ? INK.bend : shape === 'square' ? INK.stretch : INK.grip;
  return { shape, color: hot ? INK.hot : base };
}

/** Lines wide enough to be seen, and a see-through surface, in one color. */
class Highlight {
  private readonly group = new THREE.Group();
  private readonly material: LineMaterial;
  private readonly face: THREE.MeshBasicMaterial;

  constructor(private readonly d: InteriorDeps, name: string, color: number) {
    this.material = new LineMaterial({ color, linewidth: LINE_PX, ...over });
    this.face = new THREE.MeshBasicMaterial({ color, opacity: FACE_ALPHA, side: THREE.DoubleSide, forceSinglePass: true, ...over });
    this.group.name = name;
    d.overlay.add(this.group);
  }
  show(lines: readonly (readonly api.Vec3[])[], faces: readonly api.Vec3[]): void {
    this.empty();
    const at = lines.flatMap((l) => l.slice(1).flatMap((p, i) => [...l[i]!, ...p]));
    if (at.length) this.add(new LineSegments2(new LineSegmentsGeometry().setPositions(at), this.material), 9);
    if (faces.length) this.add(new THREE.Mesh(new THREE.BufferGeometry().setAttribute('position', new THREE.Float32BufferAttribute(faces.flat(), 3)), this.face), 5);
  }
  dispose(): void {
    this.empty();
    this.group.removeFromParent();
    this.material.dispose();
    this.face.dispose();
  }
  private add(o: THREE.Mesh, order: number): void {
    o.renderOrder = order;
    o.frustumCulled = false;
    o.raycast = () => undefined;
    this.group.add(o);
  }
  private empty(): void {
    for (const o of [...this.group.children] as THREE.Mesh[]) o.geometry.dispose();
    this.group.clear();
    this.d.ctx.view.viewport.invalidate();
  }
}

export class Marks implements InteriorDrawing {
  private readonly offs: (() => void)[] = [];
  private readonly rooms: Sketchpad;
  private readonly dots: Sketchpad;
  private readonly lined: Sketchpad;
  private readonly hot: Highlight;
  private readonly picked: Highlight;
  private readonly arrows: Highlight;
  private list: readonly Mark[] = [];
  private lit: Mark | null = null;
  /** The legs of the picked hallway, asked once for each state of the design. */
  private legs: { readonly of: unknown; readonly room: string; readonly space: string; readonly grabs: readonly api.Grab[] } | null = null;
  private drawnFor = '';

  constructor(private readonly d: InteriorDeps, private readonly held: HeldThing) {
    this.rooms = new Sketchpad(d, 'picked rooms');
    this.dots = new Sketchpad(d, 'hand dots', { dotPx: HANDLE_CORE_PX });
    this.lined = new Sketchpad(d, 'wall places');
    this.hot = new Highlight(d, 'pointed at', INK.hot);
    this.picked = new Highlight(d, 'picked thing', INK.shape);
    this.arrows = new Highlight(d, 'hand marks', INK.shape);
    this.offs.push(
      held.onChange(() => this.draw()),
      // The marks are so many pixels large, so they follow the zoom.
      d.ctx.view.onDraw(() => {
        if (this.key() !== this.drawnFor) this.draw();
      }),
    );
  }

  /** The mark under `px`. */
  at(px: Px): Mark | null {
    const v = this.d.ctx.view.viewport;
    const { held } = this;
    const near = (a: api.Vec3, b: api.Vec3): number => {
      if (!v.inFront(a) || !v.inFront(b)) return Infinity;
      const [p, q] = [v.project(a), v.project(b)];
      const way: Px = [q[0] - p[0], q[1] - p[1]];
      const s = way[0] * way[0] + way[1] * way[1];
      const t = s > 0 ? Math.max(0, Math.min(1, ((px[0] - p[0]) * way[0] + (px[1] - p[1]) * way[1]) / s)) : 0;
      return pxBetween(px, [p[0] + way[0] * t, p[1] + way[1] * t]);
    };
    if (held.holding) return null;
    let best: Mark | null = null;
    let far = SNAP_PX;
    for (const m of this.list) {
      const parts = m.kind === 'dot' ? [[m.at, m.at] as const] : (m.kind === 'arrow' ? this.arrow(m) : [this.ring(m)]).flatMap((l) => l.slice(1).map((p, i) => [l[i]!, p] as const));
      const off = Math.min(...parts.map(([a, b]) => near(a, b)));
      // A dot wins over the line it stands on.
      if (off < far || (off <= SNAP_PX && m.kind === 'dot' && best?.kind !== 'dot')) [best, far] = [m, off];
    }
    return best;
  }
  /** The mark that the pointer is on turns white. */
  light(m: Mark | null): void {
    if (m === this.lit) return;
    this.lit = m;
    this.draw();
  }

  update(what: ReadonlySet<InteriorChange>): void {
    if (['rooms', 'view', 'design', 'floor', 'tool', 'space', 'game'].some((w) => what.has(w as InteriorChange))) this.draw();
  }
  dispose(): void {
    for (const off of this.offs.splice(0)) off();
    for (const x of [this.rooms, this.dots, this.lined, this.hot, this.picked, this.arrows]) x.dispose();
  }

  // ------------------------------------------------------------------ what there is

  private get quiet(): boolean {
    return this.d.state.tool !== null || this.d.ctx.view.edit.on;
  }

  private marks(): readonly Mark[] {
    const { d, held } = this;
    const [room, more] = d.state.rooms;
    if (this.quiet || held.holding || held.carried || room === undefined || more !== undefined) return [];
    const out: Mark[] = [];
    const g = held.picked;
    if (g) {
      if (!(g.held === 'end' && this.turning) && ARROWS.has(g.held) && !(g.held === 'floor' && hullHas(d, room))) {
        out.push({ kind: 'arrow', of: g.of, grab: g.held === 'floor' ? markFloorHeight(g) : g, at: middleOf(g) });
      }
      const [foot, head] = g.lines;
      // An area of a body is pulled whole.
      if (g.held === 'wall' && foot && head && !/^a\d+$/.test(g.of)) {
        const at = (i: 0 | -1): api.Vec3 => middleOf({ lines: [[foot.at(i)!, head.at(i)!]], at: g.at });
        const grab: api.Grab = { ...g, held: 'stretch' };
        out.push({ kind: 'dot', of: g.of, grab, at: at(0), end: 0 }, { kind: 'dot', of: g.of, grab, at: at(-1), end: 1 });
      }
      // Always show the Twist ring on hallway ends so both Extend and Twist are discoverable without switching to Rotate.
      if (g.held === 'end') out.push({ kind: 'ring', of: g.of, grab: g, at: middleOf(g) });
    }
    for (const leg of this.legsOf(room)) out.push({ kind: 'dot', of: leg.of, grab: leg, at: leg.at });
    return out;
  }
  private get turning(): boolean {
    return this.d.ctx.view.activeTool === 'rotate';
  }

  /** What bends: each leg of a hallway, or a room of one piece, which becomes a hallway of one leg by it. */
  private legsOf(room: string): readonly api.Grab[] {
    const { d } = this;
    const of = d.host().companion;
    if (this.legs?.of === of && this.legs.room === room && this.legs.space === d.state.space) return this.legs.grabs;
    const r = recordOf(d, room);
    const ids = r?.seen.kind === 'run' ? r.seen.run.legs.map((l) => l.id) : r?.seen.kind === 'pieces' && r.seen.pieces.length === 1 ? ['l1'] : [];
    const near: api.Vec3 = r ? placed(r.frame, [0, 0, 0]) : [0, 0, 0];
    const grabs = ids.flatMap((id) => {
      const g = named(d, room, id, near);
      return g?.held === 'middle' ? [g] : [];
    });
    this.legs = { of, room, space: d.state.space, grabs };
    return grabs;
  }

  // ------------------------------------------------------------------ how it is drawn

  /** The shaft and the head of an arrow, as lines. */
  private arrow(m: Mark): api.Vec3[][] {
    const v = this.d.ctx.view.viewport;
    const ft = v.feetPerPixelAt(m.at);
    const way = m.grab.held === 'ceiling' || m.grab.held === 'floor' ? m.grab.up : m.grab.out;
    const { toward } = v.basis();
    const across = cross(way, toward);
    const l = size(across);
    const side: api.Vec3 = l > 0.05 ? plus([0, 0, 0], across, 1 / l) : m.grab.up;
    const tip = plus(m.at, way, ARROW_PX * ft);
    const back = plus(tip, way, -HEAD_PX * ft);
    return [[plus(m.at, way, ARROW_FROM * ft), tip], [plus(back, side, HEAD_PX * 0.6 * ft), tip, plus(back, side, -HEAD_PX * 0.6 * ft)]];
  }
  private ring(m: Mark): api.Vec3[] {
    const g = m.grab;
    const ft = this.d.ctx.view.viewport.feetPerPixelAt(m.at);
    // Round the opening of the hallway, and never so small that it can't be held.
    const r = Math.max(RING_PX * ft, ...g.lines.flat().map((p) => size(minus(p, m.at)) * 1.1));
    const side = cross(g.out, g.up);
    return Array.from({ length: ROUND + 1 }, (_, i) => {
      const a = (i / ROUND) * 2 * Math.PI;
      return plus(plus(m.at, g.up, Math.cos(a) * r), side, Math.sin(a) * r);
    });
  }

  /** A closed diamond outline in the camera plane around `at`, sized in screen pixels. */
  private diamond(at: api.Vec3): api.Vec3[] {
    const v = this.d.ctx.view.viewport;
    const r = DIAMOND_PX * v.feetPerPixelAt(at);
    const { right, up } = v.basis();
    const pts: api.Vec3[] = [plus(at, up, r), plus(at, right, r), plus(at, up, -r), plus(at, right, -r)];
    return [...pts, pts[0]!];
  }
  /** A closed square outline in the camera plane around `at`, sized in screen pixels. */
  private square(at: api.Vec3): api.Vec3[] {
    const v = this.d.ctx.view.viewport;
    const r = SQUARE_PX * v.feetPerPixelAt(at);
    const { right, up } = v.basis();
    const corner = (sx: number, sy: number): api.Vec3 => plus(plus(at, right, sx * r), up, sy * r);
    const pts: api.Vec3[] = [corner(-1, -1), corner(1, -1), corner(1, 1), corner(-1, 1)];
    return [...pts, pts[0]!];
  }

  /** What the marks' size and place on the screen go by. */
  private key(): string {
    const v = this.d.ctx.view.viewport;
    const at = this.list[0]?.at;
    const { up, toward } = v.basis();
    return `${this.turning} ${this.quiet} ${at ? `${v.feetPerPixelAt(at).toPrecision(3)} ${toward.map((x) => x.toFixed(2)).join()} ${up.map((x) => x.toFixed(2)).join()}` : ''}`;
  }

  private draw(): void {
    const { d, held } = this;
    const { state } = d;
    const m = held.carried;
    const away = state.rooms.some((r) => !state.atFloor(r));
    const strokes = d.ctx.view.edit.on || held.holding ? [] : state.rooms.flatMap((id) => outlineOf(d, id).map((points): Stroke => ({ points: m ? points.map((p) => placed(m, p)) : points, color: away ? INK.quiet : INK.shape })));
    this.rooms.lines(strokes);

    this.list = this.marks();
    if (this.lit && !this.list.some((x) => x.kind === this.lit!.kind && x.of === this.lit!.of && x.end === this.lit!.end)) this.lit = null;
    const same = (x: Mark): boolean => this.lit !== null && x.kind === this.lit.kind && x.of === this.lit.of && x.end === this.lit.end;
    const shapes = this.list.filter((x) => x.kind !== 'dot').map((x) => ({ lines: x.kind === 'arrow' ? this.arrow(x) : [this.ring(x)], hot: same(x) }));
    this.arrows.show(shapes.filter((x) => !x.hot).flatMap((x) => x.lines), []);
    const dotMarks = this.list.filter((x) => x.kind === 'dot').map((x) => ({ m: x, ...dotStyle(x, same(x)) }));
    this.dots.dots(dotMarks.map((x): Dot => ({ at: x.m.at, color: x.color })));
    this.dots.lines(dotMarks.flatMap((x): Stroke[] => (x.shape === 'diamond' ? [{ points: this.diamond(x.m.at), color: x.color }] : x.shape === 'square' ? [{ points: this.square(x.m.at), color: x.color }] : [])));

    const g = held.picked;
    const shown = g !== null && !held.holding && !m && !this.quiet;
    this.picked.show(shown ? g.lines : [], shown ? facesOf(g) : []);

    const white: (readonly api.Vec3[])[] = shapes.filter((x) => x.hot).flatMap((x) => x.lines);
    let faces: readonly api.Vec3[] = [];
    if (!held.holding && !m && !this.quiet && !this.lit) {
      if (held.over) {
        white.push(...held.over.lines);
        faces = facesOf(held.over);
        if (held.wallMarks?.caught) white.push(held.wallMarks.caught.line);
      } else if (held.overRoom !== null) white.push(...outlineOf(d, held.overRoom));
    }
    this.lined.lines(!faces.length || !held.wallMarks ? [] : held.wallMarks.near.map((points): Stroke => ({ points, color: INK.gray })));
    this.hot.show(white, faces);
    this.drawnFor = this.key();
  }
}

/** Whether a thing is of this room, whichever of its two names either has: a room just taken over is still picked by the name it was found by. */
export function isOf(d: Pick<InteriorDeps, 'host'>, g: Pick<api.Grab, 'room'>, id: string): boolean {
  const own = roomOfGrab(g);
  if (own === id) return true;
  const holds = (key: string, found: string): boolean => found.startsWith('read:') && (recordOf(d, key)?.parts.some((p) => p.part === Number(found.slice(5))) ?? false);
  return holds(own, id) || holds(id, own);
}
