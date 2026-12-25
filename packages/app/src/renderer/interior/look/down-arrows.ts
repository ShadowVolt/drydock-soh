// SPDX-License-Identifier: MIT
// Which way is down, wherever it isn't the ship's: small arrows on a room's floor, every 15 degrees or 20 ft where down turns, whichever is less, and a single one in a
// room that is tilted. An upright room has none.
//
// They stand on the walked parts, each of which has a down of its own and turns from the next by the room's own measure, 15 degrees or finer.
import type * as api from '@drydock-soh/core/api';
import { add, anyAcross, cross, dot, sub, times, toward } from '../../../shared/joint-math';
import { eyeOf } from '../../view/camera-math';
import { downOf, floorOf, middleOfFloor, upIn } from '../../view/room-down';
import type { InteriorDeps, InteriorDrawing } from '../deps';
import { INK, Sketchpad, type Stroke } from '../draw';
import type { InteriorChange } from '../state';
import { facesAway } from './near-walls';

type V3 = api.Vec3;
type Tri = readonly [V3, V3, V3];

/** The farthest one arrow is from the next. */
export const APART_FT = 20;
/** In a room with more than these they stand farther apart: a colony of a mile would have tens of thousands. */
const MOST = 400;
/** How long an arrow is, by how far apart they stand. */
const LONG = 0.15;

/** An arrow: where its tip touches the floor, and the up there. */
export interface DownMark {
  readonly at: V3;
  readonly up: V3;
}

/** The places on a floor every `apart` feet both ways, the middle one in its middle; at least one. */
function spread(floor: readonly Tri[], up: V3, apart: number): V3[] {
  const middle = middleOfFloor(floor);
  if (!middle) return [];
  const x = anyAcross(up);
  const y = cross(up, x);
  const flat = floor.map((t) => t.map((p) => [dot(sub(p, middle), x), dot(sub(p, middle), y)] as const));
  const out = new Map<string, V3>();
  flat.forEach((t, i) => {
    const [a, b, c] = t as [api.Vec2, api.Vec2, api.Vec2];
    const area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    if (Math.abs(area) < 1e-9) return;
    const reach = (k: 0 | 1): readonly [number, number] => [Math.ceil(Math.min(a[k], b[k], c[k]) / apart), Math.floor(Math.max(a[k], b[k], c[k]) / apart)];
    const [us, vs] = [reach(0), reach(1)];
    for (let u = us[0]; u <= us[1]; u++) {
      for (let v = vs[0]; v <= vs[1]; v++) {
        const p = [u * apart, v * apart] as const;
        const s = ((p[0] - a[0]) * (c[1] - a[1]) - (p[1] - a[1]) * (c[0] - a[0])) / area;
        const r = ((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])) / area;
        if (s < -1e-9 || r < -1e-9 || s + r > 1 + 1e-9) continue;
        const [q, m, n] = floor[i]!;
        out.set(`${u},${v}`, add(q, add(times(sub(m, q), s), times(sub(n, q), r))));
      }
    }
  });
  return out.size ? [...out.values()] : [middle];
}

/** The arrows of a room of these walked parts, and how far apart they stand. */
export function downMarks(d: api.Design, parts: readonly number[]): { readonly marks: readonly DownMark[]; readonly apart: number } {
  const none = { marks: [], apart: APART_FT };
  const down = downOf(d, parts);
  if (down.kind === 'ship' || down.kind === 'none') return none;
  const floors = parts.flatMap((id) => {
    const up = upIn(d, id);
    const floor = up ? floorOf(d, id) : [];
    return up && floor.length ? [{ up, floor }] : [];
  });
  if (down.kind === 'leans') {
    const at = middleOfFloor(floors.flatMap((f) => f.floor));
    return at ? { marks: [{ at: nearestOn(at, floors.flatMap((f) => f.floor)), up: down.up }], apart: APART_FT } : none;
  }
  // As many as their area has room for, before one is placed.
  const area = floors.reduce((n, f) => n + f.floor.reduce((m, [a, b, c]) => m + Math.hypot(...cross(sub(b, a), sub(c, a))) / 2, 0), 0);
  let apart = APART_FT;
  while (area / (apart * apart) > MOST) apart *= 2;
  return { marks: floors.flatMap(({ up, floor }) => spread(floor, up, apart).map((at) => ({ at, up }))), apart };
}
/** The middle of an L stands on no floor: then it is the middle of the triangle nearest to it. */
function nearestOn(p: V3, floor: readonly Tri[]): V3 {
  let [best, far] = [p, Infinity];
  for (const [a, b, c] of floor) {
    const n = cross(sub(b, a), sub(c, a));
    const over = (x: V3, y: V3): boolean => dot(cross(sub(y, x), sub(p, x)), n) >= -1e-9;
    if (over(a, b) && over(b, c) && over(c, a)) return p;
    const m = times(add(add(a, b), c), 1 / 3);
    const l = Math.hypot(...sub(m, p));
    if (l < far) [best, far] = [m, l];
  }
  return best;
}

export class DownArrows implements InteriorDrawing {
  private readonly pad: Sketchpad;
  private readonly offs: (() => void)[];
  /** The arrows of each room that has any. */
  private rooms: readonly { readonly parts: readonly number[]; readonly marks: readonly DownMark[]; readonly apart: number }[] = [];
  /** What the lines were drawn for last. */
  private from: readonly unknown[] = [];

  constructor(private readonly d: InteriorDeps) {
    this.pad = new Sketchpad(d, 'which way is down');
    // The near half of a cylinder is left out as one goes round it, and its arrows with it.
    this.offs = [d.ctx.view.onDraw(() => this.draw())];
    this.read();
  }

  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('view')) this.read();
    this.draw();
  }
  dispose(): void {
    for (const off of this.offs.splice(0)) off();
    this.pad.dispose();
  }

  private read(): void {
    const { design } = this.d.host();
    this.rooms = (this.d.state.view?.rooms ?? []).flatMap((r) => {
      const { marks, apart } = downMarks(design, r.parts);
      return marks.length ? [{ parts: r.parts, marks, apart }] : [];
    });
    this.from = [];
  }

  private draw(): void {
    const { ctx, previews } = this.d;
    const { viewport, scene } = ctx.view;
    const planes = scene.clipPlanes();
    const now = [this.rooms, viewport.orbit, planes, previews.now, ctx.moves.standingEye === null, ctx.jobs.interior.now];
    if (now.every((x, i) => x === this.from[i])) return;
    this.from = now;
    if (!this.rooms.length) return this.pad.lines([]);
    const eye = eyeOf(viewport.orbit);
    const along = sub(eye, viewport.orbit.target);
    // The preview draws those rooms as they will be, and these arrows are where they were.
    const changed = new Set(previews.now ? [...previews.now.parts.map((p) => p.id), ...previews.now.removed] : []);
    const strokes: Stroke[] = [];
    if (ctx.moves.standingEye === null && ctx.jobs.interior.now !== 'crew') {
      for (const r of this.rooms) {
        if (r.parts.some((id) => changed.has(id))) continue;
        for (const { at, up } of r.marks) {
          if (facesAway(up, viewport.orbit.ortho ? along : sub(eye, at))) continue;
          if (planes.some((p) => p.normal.x * at[0] + p.normal.y * at[1] + p.normal.z * at[2] + p.constant < 0)) continue;
          strokes.push(...arrow(at, up, r.apart * LONG));
        }
      }
    }
    this.pad.lines(strokes);
  }
}

/** An arrow down onto a floor, its head in two planes so that it reads from every side. */
function arrow(at: V3, up: V3, long: number): Stroke[] {
  const x = anyAcross(up);
  const y = cross(up, x);
  const barb = (way: V3, k: number): V3 => toward(toward(at, up, long * 0.35), way, long * k);
  return [
    { points: [toward(at, up, long), at], color: INK.grip },
    { points: [barb(x, 0.2), at, barb(x, -0.2)], color: INK.grip },
    { points: [barb(y, 0.2), at, barb(y, -0.2)], color: INK.grip },
  ];
}
