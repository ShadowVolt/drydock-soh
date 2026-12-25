// SPDX-License-Identifier: MIT
// A row or a ring of rooms by hand, while its form is open: white dots in the view for how far apart the copies are, how many there are and, for a ring, where its middle is.
// They change the form's own numbers and nothing of the ship; the form's preview shows what comes of it (array-form.ts).
//
// - **A row** has a dot at the second copy, which is dragged where that one goes, with another over it to go up or down, and one past the last, pulled along the row for more.
// - **A ring** has a dot at its middle, one at the second copy, dragged round for how far apart they are, and one past the last, pulled round for more. A ring that goes all
//   the way round stays closed while there are more, and opens when its copies are moved closer.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../../shared/text';
import { formatLength } from '../../units';
import type { InteriorDeps, Mods, Px } from '../deps';
import type { ActiveDrag, GripSource } from '../drag';
import { FinePointer, INK, Sketchpad, cross, dot, meet, minus, placed, plus, pxBetween, size, turnedAbout, type Dot } from '../draw';
import { levelSurface } from '../level-surface';
import { SNAP_PX, Snapper } from '../snaps';
import { PointerLine } from './line';
import { extent, type RoomsPlace } from './rooms-place';
import { gone, stepped, turnAt } from './ways';

/** A row or a ring as its form has it now, in the ship. */
export interface ArrayNow {
  readonly kind: 'row' | 'ring';
  readonly place: RoomsPlace;
  readonly count: number;
  /** From one copy of a row to the next. */
  readonly step: api.Vec3;
  /** A ring's middle, its axis of length 1, and how much of a circle it goes over, in degrees. */
  readonly through: api.Vec3;
  readonly axis: api.Vec3;
  readonly sweep: number;
}
export type ArrayChange = Partial<Pick<ArrayNow, 'count' | 'step' | 'through' | 'sweep'>>;

type GripId = 'apart' | 'up' | 'many' | 'middle';
interface Grip {
  readonly id: GripId;
  readonly at: api.Vec3;
}

/** The dot that goes up stands this far over the one beside it, and the least a copy is from the next, in feet and degrees. */
const UP_PX = 44;
const LEAST_FT = 0.5;
const LEAST_DEG = 1;
/** A row goes straight along the rooms' own axes until it is pulled aside by more than this share; its copies catch side by side within so many pixels. */
const STRAIGHT = 0.15;
const BESIDE_PX = 10;
const LOOK_FT = 30;
const ROUND = 72;

const NOWHERE: api.Vec3 = [0, 0, 0];
const whole = (sweep: number): boolean => Math.abs(sweep) >= 360 - 1e-6;
const held = (n: number): number => Math.max(2, Math.min(api.MAX_ARRAY_COUNT, Math.round(n)));

/** The turn from one copy of a ring to the next: all the way round there is one more gap than copies past the first. */
export const spacing = ({ count, sweep }: Pick<ArrayNow, 'count' | 'sweep'>): number => (whole(sweep) ? sweep / count : sweep / Math.max(1, count - 1));

/** A ring whose copies are `deg` from each other, as many as they were; it closes where there is no room left for another gap. */
export function apartBy(now: Pick<ArrayNow, 'count' | 'sweep'>, deg: number): Pick<ArrayNow, 'sweep'> {
  const way = Math.sign(deg) || 1;
  const each = Math.max(LEAST_DEG, Math.abs(deg));
  return { sweep: each * now.count >= 360 - 1e-6 ? 360 * way : way * each * (now.count - 1) };
}
/** A ring whose end was pulled `deg` further round: more copies or fewer, as far apart as they were; all the way round, one more for each gap that it was pulled. */
export function moreBy(now: Pick<ArrayNow, 'count' | 'sweep'>, deg: number): Pick<ArrayNow, 'count' | 'sweep'> {
  const each = spacing(now);
  const count = held(now.count + deg / each);
  if (whole(now.sweep)) return { count, sweep: now.sweep };
  return Math.abs(each) * count >= 360 - 1e-6 ? { count: held(360 / Math.abs(each)), sweep: 360 * (Math.sign(each) || 1) } : { count, sweep: each * (count - 1) };
}
/** A row pulled `ft` further along: as many as reach there. */
export const reaching = (count: number, step: api.Vec3, ft: number): number => held(count + ft / Math.max(size(step), LEAST_FT));

export class ArrayGrips implements GripSource {
  /** Before the view's own handles, which stand on the rooms themselves. */
  readonly first = true;
  private readonly pad: Sketchpad;
  private readonly line: PointerLine;
  private readonly off: () => void;
  private hot: GripId | null = null;
  private drag: ActiveDrag | null = null;
  private drawnFor = '';

  constructor(private readonly d: InteriorDeps, private readonly now: () => ArrayNow | null, private readonly change: (c: ArrayChange) => void) {
    this.pad = new Sketchpad(d, 'array of rooms');
    this.line = new PointerLine(d);
    // The dot that goes up stands so many pixels over the other.
    this.off = d.ctx.view.onDraw(() => {
      if (this.key() !== this.drawnFor) this.draw();
    });
  }

  takes(px: Px): boolean {
    return this.at(px) !== null;
  }
  hover(px: Px | null): void {
    const id = (px && !this.drag && this.at(px)?.id) || null;
    if (id === this.hot) return;
    this.hot = id;
    this.draw();
  }
  /** The line at the resting pointer; null beside the dots. */
  says(px: Px): string | null {
    const g = this.drag ? null : this.at(px);
    return g && TEXT.interior.hands.array.over[g.id];
  }

  start(from: Px): ActiveDrag | null {
    const g = this.at(from);
    const was = this.now();
    if (!g || !was) return null;
    const { d } = this;
    const host = d.host();
    const snapper = new Snapper(d, () => last && move(...last));
    if (g.id === 'middle') snapper.look({ min: plus(g.at, [-LOOK_FT, -LOOK_FT, -LOOK_FT]), max: plus(g.at, [LOOK_FT, LOOK_FT, LOOK_FT]) });
    const fine = new FinePointer(from);
    const way = this.wayOf(g, was, from, snapper);
    let last: readonly [Px, Mods] | null = null;
    let over = false;
    const move = (px: Px, mods: Mods): void => {
      if (over) return;
      last = [px, mods];
      const to = way(fine.at(px, mods.shift), mods);
      if (!to) return;
      this.change(to);
      const now = this.now();
      if (now) this.line.show(this.words(now, g.id));
    };
    const end = (): void => {
      if (over) return;
      over = true;
      offStep();
      snapper.dispose();
      this.line.hide();
      this.drag = null;
      d.ctx.status('');
      host.tell({ type: 'busy', on: false });
      this.draw();
    };
    // A step by somebody else, or another design: the numbers stay as they are now.
    const offStep = host.onChange(end);
    host.tell({ type: 'busy', on: true });
    d.ctx.status(TEXT.interior.hands.array.free);
    return (this.drag = {
      move,
      release: end,
      cancel: () => {
        if (!over) this.change(was.kind === 'row' ? { count: was.count, step: was.step } : { count: was.count, through: was.through, sweep: was.sweep });
        end();
      },
    });
  }

  /** Draws the dots where the numbers have them now. */
  draw(): void {
    const now = this.now();
    this.drawnFor = this.key();
    if (!now) return this.pad.clear();
    const { place: { at }, count } = now;
    const line = now.kind === 'row'
      ? [at, plus(at, now.step, count - 1)]
      : Array.from({ length: ROUND + 1 }, (_, i) => placed(turnedAbout(now.through, now.axis, (now.sweep * i) / ROUND), at));
    const grips = this.grips();
    const [apart, up] = [grips.find((g) => g.id === 'apart'), grips.find((g) => g.id === 'up')];
    this.pad.lines([
      { points: line, color: INK.shape, dashed: true },
      ...(now.kind === 'ring' ? [{ points: [now.through, at], color: INK.shape, dashed: true }] : []),
      ...(apart && up ? [{ points: [apart.at, up.at], color: INK.hot }] : []),
    ]);
    this.pad.dots(grips.map((g): Dot => ({ at: g.at, color: g.id === this.hot ? INK.shape : INK.hot })));
  }
  dispose(): void {
    this.drag?.cancel();
    this.off();
    this.line.dispose();
    this.pad.dispose();
  }

  // ------------------------------------------------------------------ the dots

  private grips(): readonly Grip[] {
    const now = this.now();
    if (!now) return [];
    const { place: { at, up }, count, step, through, axis } = now;
    if (now.kind === 'row') {
      const second = plus(at, step);
      const over = plus(second, up, UP_PX * this.d.ctx.view.viewport.feetPerPixelAt(second));
      return [{ id: 'apart', at: second }, { id: 'up', at: over }, ...(size(step) < LEAST_FT ? [] : [{ id: 'many', at: plus(at, step, count - 0.5) } as const])];
    }
    const each = spacing(now);
    const round = (deg: number): api.Vec3 => placed(turnedAbout(through, axis, deg), at);
    // A room that stands on the axis turns in place.
    const off = minus(at, through);
    const turns = size(minus(off, plus(NOWHERE, axis, dot(off, axis)))) > LEAST_FT;
    return [...(turns ? [{ id: 'apart', at: round(each) }, { id: 'many', at: round(each * (count - 0.5)) }] as const : []), { id: 'middle', at: through }];
  }
  private at(px: Px): Grip | null {
    const v = this.d.ctx.view.viewport;
    let best: Grip | null = null;
    let far = SNAP_PX;
    for (const g of this.grips()) {
      const off = v.inFront(g.at) ? pxBetween(px, v.project(g.at)) : Infinity;
      if (off <= far) [best, far] = [g, off];
    }
    return best;
  }
  private key(): string {
    const now = this.now();
    return now ? `${now.kind} ${this.d.ctx.view.viewport.feetPerPixelAt(plus(now.place.at, now.step)).toPrecision(3)}` : '';
  }
  private words(now: ArrayNow, id: GripId): string {
    const t = TEXT.interior.hands;
    const units = this.d.ctx.units();
    if (id === 'middle') {
      const off = minus(now.place.at, now.through);
      return t.array.middleAt(formatLength(size(minus(off, plus(NOWHERE, now.axis, dot(off, now.axis)))), units));
    }
    const each = now.kind === 'row' ? formatLength(size(now.step), units) : t.degrees(String(Number(Math.abs(spacing(now)).toFixed(1))));
    return t.array.said(now.count, each);
  }

  // ------------------------------------------------------------------ from the pointer to the numbers

  private wayOf(g: Grip, was: ArrayNow, from: Px, snapper: Snapper): (px: Px, mods: Mods) => ArrayChange | null {
    const { d } = this;
    if (g.id === 'middle') return this.middle(was, from, snapper);
    if (was.kind === 'ring') {
      const turned = this.round(g.at, was, from);
      const each = spacing(was);
      return (px, mods) => {
        const deg = turned(px);
        if (g.id === 'many') return moreBy(was, deg);
        const free = !snapper.on(mods);
        const to = each + deg;
        const full = (360 / was.count) * (Math.sign(to) || 1);
        // It catches where the ring closes, then at the steps of every turn, and else at whole degrees.
        if (!free && Math.abs(to - full) < 3) return apartBy(was, full);
        return apartBy(was, free ? to : mods.shift ? to : Math.round(turnAt(to, true).deg));
      };
    }
    if (g.id === 'many') {
      const dir = plus(NOWHERE, was.step, 1 / size(was.step));
      return (px) => ({ count: reaching(was.count, was.step, gone(d, g.at, dir, from, px)) });
    }
    return this.step(g, was, from, snapper);
  }

  /** Where the second copy of a row goes: over the floor of the rooms, or up and down by the dot over it. */
  private step(g: Grip, { place, step }: ArrayNow, from: Px, snapper: Snapper): (px: Px, mods: Mods) => ArrayChange | null {
    const { d } = this;
    const { frame, min, max, up } = place;
    const x: api.Vec3 = [frame[0]!, frame[4]!, frame[8]!];
    const y = cross(up, x);
    const own: api.Vec3 = [dot(step, x), dot(step, y), dot(step, up)];
    const on = levelSurface({ at: g.at, up, x });
    const start = g.id === 'up' ? null : meet(d, on, from);
    const ft = d.ctx.view.viewport.feetPerPixelAt(g.at);
    /** One of its three, side by side with the first where that is near, or on a step. */
    const caught = (to: number, wide: number, mods: Mods): number => {
      if (!snapper.on(mods) || mods.shift) return to;
      return Math.abs(Math.abs(to) - wide) < BESIDE_PX * ft ? Math.sign(to) * wide : stepped(d, g.at, to);
    };
    const inShip = (v: api.Vec3): ArrayChange => ({ step: plus(plus(plus(NOWHERE, x, v[0]), y, v[1]), up, v[2]) });
    return (px, mods) => {
      if (g.id === 'up') return inShip([own[0], own[1], caught(own[2] + gone(d, g.at, up, from, px), max[2] - min[2], mods)]);
      const uv = start && meet(d, on, px);
      // The floor seen edge on: along the row alone.
      if (!start) return inShip([caught(own[0] + gone(d, g.at, x, from, px), max[0] - min[0], mods), own[1], own[2]]);
      if (!uv) return null;
      let [a, b] = [own[0] + uv[0] - start[0], own[1] + uv[1] - start[1]];
      if (snapper.on(mods)) {
        if (Math.abs(b) < Math.abs(a) * STRAIGHT) b = 0;
        else if (Math.abs(a) < Math.abs(b) * STRAIGHT) a = 0;
      }
      return inShip([a === 0 ? 0 : caught(a, max[0] - min[0], mods), b === 0 ? 0 : caught(b, max[1] - min[1], mods), own[2]]);
    };
  }

  /** A ring's middle, in the plane the ring lies in. */
  private middle({ through, axis }: ArrayNow, from: Px, snapper: Snapper): (px: Px, mods: Mods) => ArrayChange | null {
    const { d } = this;
    const x = this.across(axis);
    const on = levelSurface({ at: through, up: axis, x });
    const start = meet(d, on, from);
    return (px, mods) => {
      if (!start) {
        const ft = gone(d, through, x, from, px);
        return { through: plus(through, x, snapper.on(mods) && !mods.shift ? stepped(d, through, ft) : ft) };
      }
      const uv = meet(d, on, px);
      if (!uv) return null;
      const [a, b] = [uv[0] - start[0], uv[1] - start[1]];
      const s = snapper.onLevel(on, [a, b], mods);
      return { through: on.toShip(s?.uv ?? (snapper.on(mods) && !mods.shift ? [stepped(d, through, a), stepped(d, through, b)] : [a, b])) };
    };
  }

  /** How many degrees the pointer went round a ring's axis from the press, more than a whole turn as well. */
  private round(at: api.Vec3, { through, axis }: ArrayNow, from: Px): (px: Px) => number {
    const { d } = this;
    const off = minus(at, through);
    const out = minus(off, plus(NOWHERE, axis, dot(off, axis)));
    const on = levelSurface({ at: minus(at, out), up: axis, x: out });
    const angle = (px: Px): number | null => {
      const uv = meet(d, on, px);
      return uv && Math.hypot(...uv) > 1e-6 ? (Math.atan2(uv[1], uv[0]) * 180) / Math.PI : null;
    };
    let last = angle(from);
    let sum = 0;
    // Seen edge on: along the way it sets out.
    const tangent = cross(axis, plus(NOWHERE, out, 1 / size(out)));
    if (last === null) return (px) => (gone(d, at, tangent, from, px) / size(out)) * (180 / Math.PI);
    return (px) => {
      const now = angle(px);
      if (now !== null) {
        sum += ((((now - last! + 180) % 360) + 360) % 360) - 180;
        last = now;
      }
      return sum;
    };
  }

  /** The way across the view that lies in the plane square to `axis`. */
  private across(axis: api.Vec3): api.Vec3 {
    const { toward, right } = this.d.ctx.view.viewport.basis();
    const v = cross(axis, toward);
    const l = size(v);
    return l > 1e-3 ? plus(NOWHERE, v, 1 / l) : right;
  }
}

/** The ring that the picked rooms open onto: a bent hallway round its middle, or a round room. In the ship; null where they open onto none. */
export function ringBeside(d: Pick<InteriorDeps, 'host'>, rooms: readonly string[], at: api.Vec3): { readonly through: api.Vec3; readonly axis: api.Vec3 } | null {
  const e = d.host().companion.rooms;
  for (const l of Object.values(e?.links ?? {})) {
    if (!l.ends.some((x) => 'room' in x && rooms.includes(x.room))) continue;
    for (const x of l.ends) {
      if (!('room' in x) || rooms.includes(x.room)) continue;
      const r = e!.rooms[x.room];
      const middle = r && middleOfRing(r.seen, x.on?.leg);
      if (!r || !middle) continue;
      const axis: api.Vec3 = [r.frame[2]!, r.frame[6]!, r.frame[10]!];
      const foot = placed(r.frame, [middle[0], middle[1], 0]);
      // Level with the rooms along the axis, where the copies go round.
      return { through: plus(foot, axis, dot(minus(at, foot), axis)), axis };
    }
  }
  return null;
}

/** The middle of a hallway's bend, that of the leg named or of a closed ring, or of a round room, in the room's own plane. */
function middleOfRing(s: api.Space, leg: string | undefined): api.Vec2 | null {
  if (s.kind === 'run') {
    const { run } = s;
    const i = leg === undefined ? (run.closed ? 0 : -1) : run.legs.findIndex((x) => x.id === leg);
    const to = run.legs[i];
    if (!to?.bulge) return null;
    const from = i === 0 ? run.start : run.legs[i - 1]!.to;
    // rust/src/interior/hands/ways.rs `circle`
    const off = (1 - to.bulge * to.bulge) / (4 * to.bulge);
    return [(from[0] + to.to[0]) / 2 - (to.to[1] - from[1]) * off, (from[1] + to.to[1]) / 2 + (to.to[0] - from[0]) * off];
  }
  if (s.kind !== 'pieces' || s.pieces.length !== 1) return null;
  const { outline } = s.pieces[0]!;
  if (outline.length < 2 || !outline.every((c) => c.bulge)) return null;
  const { min, max } = extent(outline.map((c): api.Vec3 => [c.at[0], c.at[1], 0]));
  const m: api.Vec2 = [(min[0] + max[0]) / 2, (min[1] + max[1]) / 2];
  const far = outline.map((c) => Math.hypot(c.at[0] - m[0], c.at[1] - m[1]));
  // Round only where each corner is as far from the middle, and each arc a part of that very circle.
  const turn = outline.reduce((sum, c) => sum + 4 * Math.atan(c.bulge!), 0);
  return Math.max(...far) - Math.min(...far) < 0.01 && Math.abs(Math.abs(turn) - 2 * Math.PI) < 0.01 ? m : null;
}
