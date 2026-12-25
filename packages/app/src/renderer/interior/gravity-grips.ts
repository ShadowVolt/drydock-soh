// SPDX-License-Identifier: MIT
// The point, line or curve a room's down goes to or from, drawn in the view while the panel shows its area, with an arrow
// along each of the room's axes to drag it by. A drag sets the place up as the panel's fields do: the counts follow it, Esc
// puts it back, and the panel's button makes the step, since it can change how many parts the room is cut into.
import type * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { formatLength } from '../units';
import { levelAt } from './level-surface';
import type { InteriorDeps, InteriorDrawing, Mods, Px } from './deps';
import type { ActiveDrag, GripSource } from './drag';
import { alongRay, column, cross, dot, FinePointer, INK, placed, plus, pxBetween, Sketchpad, size, type Dot, type Stroke } from './draw';
import { draftOf, gravityWith, piecesOfArea, roomBox } from './room-areas';
import type { InteriorChange } from './state';

type Down = api.GravityDown;
/** A down that has a place in the room. */
export type PlacedDown = Exclude<Down, { kind: 'flat' } | { kind: 'floor' }>;
export const hasPlace = (d: Down): d is PlacedDown => d.kind === 'point' || d.kind === 'line' || d.kind === 'curve';

/** Where a down is held, in the room's frame: its point, a place on its line, or the middle of its curve's corners. */
export function placeOf(d: PlacedDown): api.Vec3 {
  if (d.kind !== 'curve') return d.at;
  const n = Math.max(1, d.path.length);
  const mid = (i: 0 | 1): number => d.path.reduce((s, c) => s + c.at[i], 0) / n;
  return placed(d.frame, [mid(0), mid(1), 0]);
}
/** The same down with its place moved to `at`. */
export function movedTo(d: PlacedDown, at: api.Vec3): PlacedDown {
  if (d.kind !== 'curve') return { ...d, at };
  const was = placeOf(d);
  const m = [...d.frame];
  for (const k of [0, 1, 2]) m[4 * k + 3] = m[4 * k + 3]! + at[k]! - was[k]!;
  return { ...d, frame: m as unknown as api.Mat4 };
}

const ARROW_PX = 56;
const REACH_PX = 9;
/** The ring of small arrows that say which way down goes there. */
const TICKS = 8;
const TICK_PX: readonly [number, number] = [18, 34];

/** Where a down goes, as lines in the ship: the line across the whole room, or the curve, and small arrows round a point or a line that say which way. `px`: how many feet a pixel is there. */
export function downStrokes(frame: api.Mat4, down: PlacedDown, box: api.Box, px: number): readonly Stroke[] {
  const at = placeOf(down);
  if (down.kind === 'curve') return [{ points: levelAt(0).trace(down.path, down.closed).map((p) => placed(frame, placed(down.frame, p))), color: INK.shape }];
  const along = down.kind === 'line' ? unit(down.along) : null;
  const strokes: Stroke[] = [];
  if (along) {
    const long = size([box.max[0] - box.min[0], box.max[1] - box.min[1], box.max[2] - box.min[2]]) / 2 + ARROW_PX * px;
    strokes.push({ points: [plus(at, along, -long), plus(at, along, long)].map((p) => placed(frame, p)), color: INK.shape });
  }
  const [x, y] = across(along ?? [0, 1, 0]);
  for (let i = 0; i < TICKS; i++) {
    const a = (i / TICKS) * 2 * Math.PI;
    const way = plus(scaled(x, Math.cos(a)), y, Math.sin(a));
    const side = plus(scaled(x, -Math.sin(a)), y, Math.cos(a));
    const [tail, tip] = down.to === 'out' ? TICK_PX : [TICK_PX[1], TICK_PX[0]];
    const back = down.to === 'out' ? -5 : 5;
    const p = (far: number, off = 0): api.Vec3 => placed(frame, plus(plus(at, way, far * px), side, off * px));
    strokes.push({ points: [p(tail), p(tip)], color: INK.shape }, { points: [p(tip + back, 4), p(tip), p(tip + back, -4)], color: INK.shape });
  }
  return strokes;
}

interface Grip {
  /** The room's axis it goes along. */
  readonly axis: 0 | 1 | 2;
  readonly at: api.Vec3;
}

export class GravityGrips implements GripSource, InteriorDrawing {
  private readonly pad: Sketchpad;
  private readonly offs: (() => void)[];
  private grips: readonly Grip[] = [];
  private hot: number | null = null;
  private hinted = false;
  private drag: ActiveDrag | null = null;
  private drawnFor = '';

  constructor(private readonly d: InteriorDeps) {
    this.pad = new Sketchpad(d, 'where down goes');
    this.offs = [
      draftOf(d).onChange(() => this.draw()),
      // The arrows are as long in pixels however near the camera is.
      d.ctx.view.onDraw(() => {
        if (this.key() !== this.drawnFor) this.draw();
      }),
    ];
    this.draw();
  }

  takes(px: Px): boolean {
    return !this.quiet() && this.gripAt(px) !== null;
  }
  hover(px: Px | null): void {
    const axis = px && !this.quiet() ? (this.gripAt(px)?.axis ?? null) : null;
    if (axis === this.hot) return;
    this.hot = axis;
    if (axis !== null) this.d.ctx.status(TEXT.interior.gravity.grip);
    else if (this.hinted) this.d.ctx.status('');
    this.hinted = axis !== null;
    this.draw();
  }

  start(from: Px): ActiveDrag | null {
    const grip = this.gripAt(from);
    const draft = draftOf(this.d);
    const { record, room } = draft;
    const down = this.down();
    if (!grip || !record || !down) return null;
    const { d } = this;
    const [areas, at, had] = [draft.areas('gravity'), draft.shown('gravity'), draft.has('gravity')];
    const area = areas[at]!;
    const start = placeOf(down);
    const dir = column(record.frame, grip.axis);
    const inShip = placed(record.frame, start);
    const t0 = alongRay(d, from, inShip, dir);
    if (t0 === null) return null;
    const fine = new FinePointer(from);
    // Another room, or a step under the drag: what it held is no longer so.
    const same = (): boolean => draft.room === room && draft.record?.frame === record.frame && JSON.stringify(draft.record.gravity) === JSON.stringify(record.gravity);
    let over = false;
    const end = (): void => {
      over = true;
      if (this.drag === mine) this.drag = null;
      d.host().tell({ type: 'busy', on: false });
      this.draw();
    };
    const mine: ActiveDrag = {
      move: (px: Px, mods: Mods) => {
        if (over) return;
        if (!same()) {
          end();
          return d.ctx.status(TEXT.interior.dragEnded, 'warning');
        }
        const t = alongRay(d, fine.at(px, mods.shift), inShip, dir);
        if (t === null) return;
        const to = start.map((x, k) => (k === grip.axis ? x + t - t0 : x)) as unknown as api.Vec3;
        draft.set('gravity', gravityWith(areas, piecesOfArea(areas, at), { ...area, down: movedTo(down, to) }), at);
        d.ctx.status(TEXT.interior.gravity.moved(formatLength(t - t0, d.ctx.units())));
      },
      release: () => {
        if (over) return;
        end();
        d.ctx.status(draft.has('gravity') ? TEXT.interior.card.down.pressSet : '');
      },
      cancel: () => {
        if (over) return;
        end();
        if (!same()) return;
        if (had) draft.set('gravity', areas, at);
        else draft.drop('gravity');
      },
    };
    this.drag = mine;
    this.hot = grip.axis;
    d.host().tell({ type: 'busy', on: true });
    return mine;
  }

  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('rooms') || what.has('design') || what.has('view')) draftOf(this.d).follow();
    this.draw();
  }
  dispose(): void {
    this.drag?.cancel();
    for (const off of this.offs) off();
    this.pad.dispose();
  }

  /** A tool or edit mode has the clicks. */
  private quiet(): boolean {
    return this.d.state.tool !== null || this.d.ctx.view.edit.on;
  }
  private down(): PlacedDown | null {
    const draft = draftOf(this.d);
    const area = draft.record && draft.areas('gravity')[draft.shown('gravity')];
    return area && area.mode === 'on' && hasPlace(area.down) ? area.down : null;
  }
  private gripAt(px: Px): Grip | null {
    const v = this.d.ctx.view.viewport;
    const near = this.grips.map((g) => ({ g, far: pxBetween(px, v.project(g.at)) })).filter((x) => x.far <= REACH_PX);
    return near.sort((a, b) => a.far - b.far)[0]?.g ?? null;
  }

  private key(): string {
    const down = this.down();
    const r = draftOf(this.d).record;
    if (!down || !r) return '';
    const v = this.d.ctx.view.viewport;
    const at = placed(r.frame, placeOf(down));
    return `${this.quiet()} ${v.feetPerPixelAt(at).toPrecision(3)}`;
  }

  private draw(): void {
    this.drawnFor = this.key();
    this.grips = [];
    const down = this.down();
    const r = draftOf(this.d).record;
    if (!down || !r) return this.pad.clear();
    const here = placed(r.frame, placeOf(down));
    const px = this.d.ctx.view.viewport.feetPerPixelAt(here);
    const along = down.kind === 'line' ? unit(down.along) : null;
    const strokes = [...downStrokes(r.frame, down, roomBox(this.d, r), px)];
    const dots: Dot[] = [{ at: here, color: INK.shape }];

    // An arrow for each axis that moves it; along its own line nothing changes.
    if (!this.quiet()) {
      this.grips = ([0, 1, 2] as const).filter((k) => !along || Math.abs(along[k]) < 0.99).map((axis) => ({ axis, at: plus(here, column(r.frame, axis), ARROW_PX * px) }));
      for (const g of this.grips) {
        const color = g.axis === this.hot ? INK.hot : INK.grip;
        strokes.push({ points: [here, g.at], color });
        dots.push({ at: g.at, color });
      }
    }
    this.pad.lines(strokes);
    this.pad.dots(dots);
  }
}

const scaled = (a: api.Vec3, k: number): api.Vec3 => [a[0] * k, a[1] * k, a[2] * k];
const unit = (a: api.Vec3): api.Vec3 => scaled(a, 1 / (size(a) || 1));
/** Two unit axes square to the unit `a` and to each other. */
function across(a: api.Vec3): readonly [api.Vec3, api.Vec3] {
  const least = [0, 1, 2].reduce((m, k) => (Math.abs(a[k]!) < Math.abs(a[m]!) ? k : m), 0);
  const e = [0, 1, 2].map((k) => (k === least ? 1 : 0)) as unknown as api.Vec3;
  const x = unit(plus(e, a, -dot(e, a)));
  return [x, cross(a, x)];
}
