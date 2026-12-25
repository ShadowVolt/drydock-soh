// SPDX-License-Identifier: MIT
// A person beside what is held, for its size, with their feet on the floor there and their head up as down has it. Where they would be lost on the screen they get a ring
// and a line to their place.
import * as api from '@drydock-soh/core/api';
import { add, anyAcross, cross, squareTo, times, toward } from '../../../shared/joint-math';
import { upIn, walkedAt } from '../../view/room-down';
import type { InteriorDeps, InteriorDrawing } from '../deps';
import { INK, Sketchpad } from '../draw';
import { Figure, type Limb } from '../operator-figure';
import { playerSize } from '../players';
import type { InteriorChange } from '../state';

type V3 = api.Vec3;

/** How tall the default human stands; the ship's players may be of another size (players.ts). */
export const PERSON_FT = 5.9;
/** Under this height on the screen they are drawn with the ring. */
export const LOST_PX = 12;
/** The ring's middle over their place, its radius, and how high the person in it is, on the screen. */
const RING_PX = { over: 46, round: 16, tall: 22 } as const;
/** How far into the room they stand from a wall that is held, and to the side of what is held. */
const INTO_FT = 2.5;
const ASIDE_FT = 2;
/** What a pull makes ahead of the wall, where they go along and stand in it. */
const AHEAD: ReadonlySet<api.As> = new Set<api.As>(['bay', 'hallway', 'room', 'longer', 'wall']);

export interface Stand {
  readonly feet: V3;
  readonly up: V3;
  /** To their left, along the thing. */
  readonly side: V3;
}

/** Where somebody stands beside a thing of a room: in the room, on the floor under it. */
export function besideGrab(d: api.Design, g: Pick<api.Grab, 'at' | 'out' | 'up'>): Stand {
  const level = squareTo(g.out, g.up);
  const side = level ? cross(g.up, level) : anyAcross(g.up);
  const into = level ? toward(g.at, level, -INTO_FT) : g.at;
  // Beside it, else before it, in a room too narrow for that; a little over the floor and under the ceiling too, for one that is held itself.
  for (const p of [toward(into, side, ASIDE_FT), into, g.at]) {
    for (const over of [0, 0.5, -0.5]) {
      const q = toward(p, g.up, over);
      const id = walkedAt(d, q);
      if (id === null) continue;
      const up = upIn(d, id) ?? g.up;
      return { feet: toward(q, up, -api.heightAboveFloor(d, q, null, up)), up, side: squareTo(side, up) ?? anyAcross(up) };
    }
  }
  return { feet: into, up: g.up, side };
}

/** Listens to `d.held` and to the preview shown. */
export class Person implements InteriorDrawing {
  private readonly figure: Figure;
  private readonly pad: Sketchpad;
  private readonly offs: (() => void)[];
  /** Where they stand by the thing as it was at the press; null while nothing is held. */
  private stand: { readonly of: api.Grab | null; readonly at: Stand } | null = null;
  private from: readonly unknown[] = [];

  constructor(private readonly d: InteriorDeps) {
    this.figure = new Figure(d);
    this.pad = new Sketchpad(d, 'person');
    this.offs = [d.held.onChange(() => this.follow()), d.previews.onShown(() => this.follow()), d.ctx.view.onDraw(() => this.draw())];
  }

  update(_what: ReadonlySet<InteriorChange>): void {}
  dispose(): void {
    for (const off of this.offs.splice(0)) off();
    this.figure.dispose();
    this.pad.dispose();
  }

  private follow(): void {
    const { held, previews } = this.d;
    const g = held.over ?? held.picked;
    if (!held.holding) this.stand = null;
    else if (g) {
      // The design stands still while something is held, so the floor is asked about once.
      if (!this.stand || this.stand.of === null) this.stand = { of: g, at: besideGrab(this.d.host().design, g) };
    } else if (previews.now) this.stand = { of: null, at: inPreview(previews.now.parts) ?? { feet: [0, 0, 0], up: [0, 0, 1], side: [1, 0, 0] } };
    this.draw();
  }

  private draw(): void {
    const { stand } = this;
    const { held, ctx } = this.d;
    const { viewport } = ctx.view;
    const now = [stand, held.means, viewport.orbit, viewport.cssSize[1], playerSize(this.d)];
    if (now.every((x, i) => x === this.from[i])) return;
    this.from = now;
    if (!stand) {
      this.figure.hide();
      return this.pad.lines([]);
    }
    const { up, side } = stand.at;
    const m = held.means;
    const out = stand.of && m && m.feet > 0 && AHEAD.has(m.what) ? squareTo(stand.of.out, up) : null;
    const feet = out ? toward(stand.at.feet, out, m!.feet) : stand.at.feet;
    const ft = viewport.feetPerPixelAt(feet);
    const tall = PERSON_FT * playerSize(this.d);
    if (tall / ft >= LOST_PX) {
      this.pad.lines([]);
      return this.figure.show(limbs(feet, up, side, tall), rim(feet, cross(up, side), side, 1.2 * playerSize(this.d)), INK.grip, ft);
    }
    // Drawn on the screen's own plane, since their up may point at the viewer.
    const b = viewport.basis();
    const middle = toward(feet, b.up, RING_PX.over * ft);
    const ring = rim(middle, b.right, b.up, RING_PX.round * ft);
    this.pad.lines([{ points: [...ring, ring[0]!], color: INK.grip }, { points: [feet, toward(middle, b.up, -RING_PX.round * ft)], color: INK.grip }]);
    this.figure.show(limbs(toward(middle, b.up, (-RING_PX.tall / 2) * ft), b.up, b.right, RING_PX.tall * ft), [], INK.grip, ft);
  }
}

/** The middle of the floor of what a preview draws: for a room that is being drawn, which nobody has a thing of yet. */
function inPreview(parts: readonly { readonly positions: Float32Array }[]): Stand | null {
  const min = [Infinity, Infinity, Infinity];
  const max = [-Infinity, -Infinity, -Infinity];
  for (const { positions } of parts) positions.forEach((x, i) => ((min[i % 3] = Math.min(min[i % 3]!, x)), (max[i % 3] = Math.max(max[i % 3]!, x))));
  if (!(max[0]! >= min[0]!)) return null;
  return { feet: [(min[0]! + max[0]!) / 2, (min[1]! + max[1]!) / 2, min[2]!], up: [0, 0, 1], side: [1, 0, 0] };
}

/** A circle round `at` through the unit ways `x` and `y`. */
const rim = (at: V3, x: V3, y: V3, r: number): V3[] => Array.from({ length: 24 }, (_, i) => toward(toward(at, x, r * Math.cos((i * Math.PI) / 12)), y, r * Math.sin((i * Math.PI) / 12)));

/** Somebody who stands with their arms a little out, `tall` feet high. */
function limbs(feet: V3, up: V3, side: V3, tall: number): Limb[] {
  const p = (over: number, aside: number): V3 => add(feet, add(times(up, over * tall), times(side, aside * tall)));
  const color = INK.grip;
  const r = 0.035 * tall;
  return [
    ...([1, -1] as const).flatMap((s) => [
      { points: [p(0.02, 0.07 * s), p(0.47, 0.05 * s)], r, color },
      { points: [p(0.78, 0.1 * s), p(0.6, 0.15 * s), p(0.44, 0.16 * s)], r: r * 0.8, color },
    ]),
    { points: [p(0.5, 0), p(0.78, 0)], r: 0.07 * tall, color },
    { points: [p(0.93, 0)], r: 0.065 * tall, color },
  ];
}
const times2 = (a: V3, k: number): V3 => [a[0] * k, a[1] * k, a[2] * k];
