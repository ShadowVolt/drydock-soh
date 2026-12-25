// SPDX-License-Identifier: MIT
// The one who works the picked station, drawn where the game puts them: sitting or standing, on their spot on the floor,
// with an arrow the way they face. The figure is dragged along the floor, the dot before it turns it, and the one over its
// head raises it. Moved, it snaps to straight in front of the screen; turned, to 15 degrees from it, and to the screen
// itself, which it then follows. What is wrong with a place is said while it is dragged there, and the figure turns red.
import * as api from '@drydock-soh/core/api';
import type { OperatorNow } from '../../shared/interior-protocol';
import { TEXT } from '../../shared/text';
import { VIEW_COLOURS } from '../theme';
import { formatLength } from '../units';
import { levelSurface } from './level-surface';
import type { InteriorDeps, InteriorDrawing, Mods, Px } from './deps';
import { EditDrag, type ActiveDrag, type GripSource } from './drag';
import { alongRay, column, cross, dot, FinePointer, INK, meet, minus, placed, plus, pxBetween, size, Sketchpad, times, turnedAbout, undone, type Dot, type Stroke } from './draw';
import { Figure, type Limb } from './operator-figure';
import { operatorOf, SEAT_FT, wrongWords, type OperatorPlace } from './operator-place';
import type { InteriorChange } from './state';

type V3 = api.Vec3;
type Held = 'move' | 'turn' | 'height';
/** Where they are: `screen` for one who follows the screen. */
interface Stand {
  readonly at: V3;
  readonly facing: V3 | 'screen';
}

const REACH_PX = 9;
/** A press this near a line of the figure takes the figure. */
const BODY_PX = 6;
const TURN_PX = 46;
const OVER_PX = 26;
const SPOT_FT = 1;
const HEAD_FT = 0.42;
const TURN_STEP = 15;
const TURN_NEAR = 4;
const LEAST = 1e-4;

const unit = (a: V3): V3 => plus([0, 0, 0], a, 1 / (size(a) || 1));
/** What of `v` is level with the floor, as a unit; null when it is straight up or down. */
function level(v: V3, up: V3): V3 | null {
  const flat = plus(v, up, -dot(v, up));
  return size(flat) < 1e-6 ? null : unit(flat);
}
const onSnap = (d: InteriorDeps, mods: Mods): boolean => d.state.snap !== mods.ctrl;

export class OperatorGrips implements GripSource, InteriorDrawing {
  readonly first = true;
  private readonly pad: Sketchpad;
  private readonly figure: Figure;
  private readonly place: OperatorPlace;
  private readonly offs: (() => void)[];
  private grips: readonly { readonly held: Held; readonly at: V3 }[] = [];
  private body: readonly (readonly V3[])[] = [];
  private hot: Held | null = null;
  private hinted = false;
  private drag: ActiveDrag | null = null;
  /** Where a drag has them, kept after its step until the new place is asked for; `now`: what the preview found there. */
  private carried: { readonly stand: Stand; now: OperatorNow } | null = null;
  /** Where they come to be while their station is dragged, or anything else shows it moved; null: where they are. */
  private passing: OperatorNow | null = null;
  private drawnFor = '';

  constructor(private readonly d: InteriorDeps) {
    this.pad = new Sketchpad(d, 'operator');
    this.figure = new Figure(d);
    this.place = operatorOf(d);
    let last = this.place.now;
    this.offs = [
      this.place.onChange(() => {
        // The place after the step is here: what the drag showed goes.
        if (!this.drag && this.place.now !== last) this.carried = null;
        last = this.place.now;
        this.draw();
      }),
      d.ctx.view.onDraw(() => {
        if (this.key() !== this.drawnFor) this.draw();
      }),
      d.previews.onShown((a) => {
        const found = a?.figures?.operator ?? null;
        const now = !this.drag && found !== null && found.part === this.place.part ? found : null;
        if (now === this.passing) return;
        this.passing = now;
        this.draw();
      }),
    ];
    this.draw();
  }

  takes(px: Px): boolean {
    return this.heldAt(px) !== null;
  }
  hover(px: Px | null): void {
    const hot = px ? (this.heldAt(px)?.held ?? null) : null;
    if (hot === this.hot) return;
    this.hot = hot;
    if (hot) this.d.ctx.status(TEXT.interior.operator.hint[hot]);
    else if (this.hinted) this.d.ctx.status('');
    this.hinted = hot !== null;
    this.draw();
  }

  start(from: Px): ActiveDrag | null {
    const now = this.place.now;
    const grip = this.heldAt(from);
    if (!now || !grip) return null;
    const { d } = this;
    const { held } = grip;
    const was: Stand = { at: now.at, facing: now.facesScreen ? 'screen' : now.facing };
    const follow = this.follow(held, now, grip.at, from);
    if (!follow) return null;
    const t = TEXT.interior.drag;
    const len = (ft: number): string => formatLength(ft, d.ctx.units());
    /** The place with a typed amount in the pointer's: along the way it went, up, or turned from how they stood. */
    const typedTo = (to: Stand, typed: number | null): Stand => {
      if (typed === null) return to;
      if (held === 'turn') return { ...was, facing: turnBy(now, typed) };
      const way = held === 'height' ? now.up : level(minus(to.at, was.at), now.up);
      return way ? { ...was, at: plus(was.at, way, typed) } : to;
    };
    let said = '';
    const words = (): string => [said, ...(this.carried ? wrongWords(this.carried.now) : []), t.typeIt].join(' ');
    const say = (): void => d.ctx.status(words(), this.carried?.now.wrong.length ? 'warning' : undefined);
    const drag = new EditDrag<Stand>(d, {
      rooms: this.place.rooms,
      label: () => TEXT.interior.operator.label[held === 'turn' ? 'turn' : 'move'],
      edits: (to, typed) => {
        const s = typedTo(to, typed);
        const edit: api.OperatorPlace = held === 'turn' ? (same(s.facing, was.facing) ? {} : { facing: s.facing }) : size(minus(s.at, was.at)) < LEAST ? {} : { at: s.at };
        return Object.keys(edit).length ? [api.setOperatorPlace(now.part, edit)] : null;
      },
      want: { operator: now.part },
      typedAs: held === 'turn' ? 'degrees' : 'length',
      says: (to, typed) => {
        const s = typedTo(to, typed);
        // Back where they stood, what was found elsewhere no longer holds.
        const still = same(s.facing, was.facing) && size(minus(s.at, was.at)) < LEAST;
        this.carried = { stand: s, now: still ? now : (this.carried?.now ?? now) };
        const went = minus(s.at, was.at);
        if (held === 'turn') said = s.facing === 'screen' ? `${TEXT.interior.operator.facesScreen}.` : `${t.turn(String(Number(turnOf(now, s.facing).toFixed(1))))}.`;
        else said = `${held === 'height' ? t.up(len(dot(went, now.up))) : t.move(len(size(went)))}.`;
        this.draw();
        return words();
      },
      ended: (made) => {
        offShown();
        this.drag = null;
        if (!made) this.carried = null;
        this.draw();
      },
    });
    const offShown = d.previews.onShown((a) => {
      const found = a?.figures?.operator;
      if (!found || !this.carried || !drag.live) return;
      this.carried.now = found;
      this.draw();
      say();
    });
    const fine = new FinePointer(from);
    this.hot = held;
    return (this.drag = {
      move: (px, mods) => {
        const to = drag.live ? follow(fine.at(px, mods.shift), mods) : null;
        if (to) drag.to(to);
      },
      key: (e) => drag.key(e),
      release: () => void drag.release(),
      cancel: () => drag.cancel(),
    });
  }

  update(what: ReadonlySet<InteriorChange>): void {
    this.place.update(what);
    this.draw();
  }
  dispose(): void {
    this.drag?.cancel();
    for (const off of this.offs) off();
    this.pad.dispose();
    this.figure.dispose();
  }

  // ------------------------------------------------------------------ from the pointer to a place

  private follow(held: Held, now: OperatorNow, grabbed: V3, from: Px): ((px: Px, mods: Mods) => Stand | null) | null {
    const { d } = this;
    const { up } = now;
    const facing = now.facesScreen ? ('screen' as const) : now.facing;
    if (held === 'height') {
      const t0 = alongRay(d, from, grabbed, up);
      // The floor, or a seat's height over it, is where they belong.
      const home = now.overFloorFt === null ? null : (now.seated ? SEAT_FT : 0) - now.overFloorFt;
      return t0 === null ? null : (px, mods) => {
        const t = alongRay(d, px, grabbed, up);
        if (t === null) return null;
        const near = d.ctx.view.viewport.feetPerPixelAt(now.at) * REACH_PX;
        const by = home !== null && onSnap(d, mods) && Math.abs(t - t0 - home) < near ? home : t - t0;
        return { at: plus(now.at, up, by), facing };
      };
    }
    if (held === 'turn') {
      const plane = levelSurface({ at: now.at, up, x: level(now.facing, up) ?? [1, 0, 0] });
      const angle = (px: Px): number | null => {
        const uv = meet(d, plane, px);
        return uv && Math.hypot(...uv) > 1e-6 ? (Math.atan2(uv[1], uv[0]) * 180) / Math.PI : null;
      };
      const a0 = angle(from);
      const screen = screenWay(now, now.at);
      const off = screen ? turnOf(now, screen) : 0;
      return a0 === null ? null : (px, mods) => {
        const a = angle(px);
        if (a === null) return null;
        const by = a - a0;
        const step = Math.round((by - off) / TURN_STEP) * TURN_STEP;
        if (!onSnap(d, mods) || Math.abs(by - off - step) > TURN_NEAR) return { at: now.at, facing: turnBy(now, by) };
        return { at: now.at, facing: screen && ((step % 360) + 360) % 360 === 0 ? 'screen' : turnBy(now, off + step) };
      };
    }
    // Level, by the place that was pressed.
    const carry = levelSurface({ at: grabbed, up, x: level(now.facing, up) ?? [1, 0, 0] });
    const uv0 = meet(d, carry, from);
    if (!uv0) return null;
    const back = undone(carry.frameAt(uv0));
    return (px, mods) => {
      const uv = meet(d, carry, px);
      if (!uv) return null;
      let at = placed(times(carry.frameAt(uv), back), now.at);
      const out = now.screen && level(now.screen.out, up);
      if (out && onSnap(d, mods)) {
        const side = cross(up, out);
        const aside = dot(minus(at, now.screen!.at), side);
        if (Math.abs(aside) < d.ctx.view.viewport.feetPerPixelAt(at) * REACH_PX) at = plus(at, side, -aside);
      }
      return { at, facing };
    };
  }

  // ------------------------------------------------------------------ the figure

  /** A tool or edit mode has the clicks. */
  private quiet(): boolean {
    return this.d.state.tool !== null || this.d.ctx.view.edit.on;
  }
  /** The figure as it is drawn now; null: nobody, or on a floor that isn't shown. */
  private shown(): (OperatorNow & { readonly facing: V3 }) | null {
    const now = this.place.now;
    if (!now) return null;
    if (this.place.room !== null && !this.d.state.atFloor(this.place.room)) return null;
    if (this.passing) return this.passing;
    if (!this.carried) return now;
    const { stand, now: found } = this.carried;
    return { ...found, at: stand.at, facing: stand.facing === 'screen' ? (screenWay(now, stand.at) ?? found.facing) : stand.facing };
  }

  private heldAt(px: Px): { readonly held: Held; readonly at: V3 } | null {
    if (this.quiet() || this.drag || !movable(this.place.now)) return null;
    const v = this.d.ctx.view.viewport;
    const near = this.grips.filter((g) => v.inFront(g.at)).map((g) => ({ g, far: pxBetween(px, v.project(g.at)) })).filter((x) => x.far <= REACH_PX).sort((a, b) => a.far - b.far)[0];
    if (near) return near.g;
    let best: { at: V3; far: number } | null = null;
    for (const line of this.body) {
      if (!line.every((p) => v.inFront(p))) continue;
      for (let i = 1; i < line.length; i++) {
        const [a, b] = [line[i - 1]!, line[i]!];
        const [p, q] = [v.project(a), v.project(b)];
        const [x, y] = [q[0] - p[0], q[1] - p[1]];
        const t = Math.min(1, Math.max(0, ((px[0] - p[0]) * x + (px[1] - p[1]) * y) / (x * x + y * y || 1)));
        const far = Math.hypot(p[0] + x * t - px[0], p[1] + y * t - px[1]);
        if (far <= BODY_PX && (!best || far < best.far)) best = { at: plus(a, minus(b, a), t), far };
      }
    }
    return best && { held: 'move', at: best.at };
  }

  private key(): string {
    const o = this.place.now;
    if (!o) return '';
    const v = this.d.ctx.view.viewport;
    return `${this.quiet()} ${v.feetPerPixelAt(o.at).toPrecision(3)} ${v.camera.quaternion.toArray().map((x) => x.toFixed(2)).join()}`;
  }

  private draw(): void {
    this.drawnFor = this.key();
    this.grips = this.body = [];
    const o = this.shown();
    if (!o) {
      this.figure.hide();
      return this.pad.clear();
    }
    const v = this.d.ctx.view.viewport;
    const ft = v.feetPerPixelAt(o.at);
    const { up } = o;
    const f = level(o.facing, up) ?? column(levelSurface({ at: o.at, up, x: [1, 0, 0] }).frameAt([0, 0]), 0);
    const s = cross(f, up);
    const p = (ahead: number, aside: number, high: number): V3 => plus(plus(plus(o.at, f, ahead), s, aside), up, high);
    const spot = o.overFloorFt !== null && o.overFloorFt < 8 ? -o.overFloorFt : o.seated ? -SEAT_FT : 0;
    const round = (mid: V3, r: number, a: V3, b: V3, n = 24): V3[] => Array.from({ length: n + 1 }, (_, i) => plus(plus(mid, a, r * Math.cos((2 * Math.PI * i) / n)), b, r * Math.sin((2 * Math.PI * i) / n)));
    const [neck, head] = o.seated ? [1.8, 2.5] : [4.55, 5.25];
    const figure: V3[][] = o.seated
      ? [[p(0, 0, 0), p(0, 0, neck)], ...[-0.35, 0.35].map((k) => [p(0, 0, 0), p(0, k, 0), p(1.5, k, 0), p(1.5, k, -SEAT_FT)]), ...[-0.7, 0.7].map((k) => [p(0, 0, neck - 0.25), p(0, k, neck - 0.3), p(0.2, k, 0.7), p(1.1, k * 0.7, 0.8)])]
      : [[p(0, 0, 2.8), p(0, 0, neck)], ...[-0.35, 0.35].map((k) => [p(0, k * 0.5, 2.8), p(0, k, 0)]), ...[-0.7, 0.7].map((k) => [p(0, 0, neck - 0.25), p(0, k, neck - 0.3), p(0, k * 1.1, 2.6)])];
    const spine = figure[0]!;
    const rim = round(p(0, 0, spot), SPOT_FT, f, s);
    this.body = [...figure, round(p(0, 0, head), HEAD_FT, f, up), round(p(0, 0, head), HEAD_FT, s, up), rim];
    const bad = o.wrong.length > 0 || (!this.carried && !this.passing && this.place.wrongs().length > 0);
    const color = bad ? INK.wrong : this.hot === 'move' ? INK.hot : INK.shape;
    // Never thinner than a few pixels, from however far.
    const limbs: Limb[] = [
      ...figure.map((points) => ({ points, r: Math.max(points === spine ? 0.36 : 0.15, 1.2 * ft), color })),
      { points: [p(0, 0, head)], r: Math.max(HEAD_FT, 2.5 * ft), color },
      { points: rim, r: 1.2 * ft, color },
    ];
    const strokes: Stroke[] = [];

    const free = movable(o) && !this.quiet() && !this.passing;
    const far = Math.max(SPOT_FT + 1, TURN_PX * ft);
    const turnInk = this.hot === 'turn' ? INK.hot : VIEW_COLOURS.doorHelper;
    const ink = free ? turnInk : color;
    const barb = 7 * ft;
    limbs.push({ points: [p(SPOT_FT, 0, spot), p(far, 0, spot)], r: 1.2 * ft, color: ink });
    const dots: Dot[] = [];
    if (free) {
      const grips: { held: Held; at: V3 }[] = [{ held: 'move', at: p(0, 0, 0) }, { held: 'turn', at: p(far, 0, spot) }];
      const over = p(0, 0, head + HEAD_FT + OVER_PX * ft);
      // From straight above there is no dragging a height.
      if (pxBetween(v.project(p(0, 0, head)), v.project(over)) >= OVER_PX / 2) {
        grips.push({ held: 'height', at: over });
        strokes.push({ points: [p(0, 0, head + HEAD_FT), over], color: this.hot === 'height' ? INK.hot : VIEW_COLOURS.axisZ });
      }
      // While it is dragged the figure alone shows where it goes.
      if (!this.drag) this.grips = grips;
      for (const g of grips) if (!this.drag || g.held === this.hot) dots.push({ at: g.at, color: g.held === this.hot ? INK.hot : g.held === 'turn' ? VIEW_COLOURS.doorHelper : g.held === 'height' ? VIEW_COLOURS.axisZ : bad ? INK.wrong : INK.shape });
    } else limbs.push({ points: [p(far - barb, barb * 0.6, spot), p(far, 0, spot), p(far - barb, -barb * 0.6, spot)], r: 1.2 * ft, color: ink });
    this.figure.show(limbs, rim, color, ft);
    this.pad.lines(strokes);
    this.pad.dots(dots);
  }
}

/** A station's operator and a turret's gunner can be put elsewhere; a console's goes with the console. */
const movable = (o: OperatorNow | null): boolean => o !== null && o.of !== 'console';
const same = (a: Stand['facing'], b: Stand['facing']): boolean => (a === 'screen' || b === 'screen' ? a === b : dot(a, b) > 1 - 1e-9);
/** Which way the screen is from `at`. */
const screenWay = (o: OperatorNow, at: V3): V3 | null => o.screen && level(minus(o.screen.at, at), o.up);
/** Their facing turned by `deg` about up. */
function turnBy(o: OperatorNow, deg: number): V3 {
  const f = level(o.facing, o.up) ?? [1, 0, 0];
  return placed(turnedAbout([0, 0, 0], o.up, deg), f);
}
/** How far `to` is turned from their facing, in degrees. */
function turnOf(o: OperatorNow, to: V3): number {
  const f = level(o.facing, o.up) ?? [1, 0, 0];
  return (Math.atan2(dot(cross(f, to), o.up), dot(f, to)) * 180) / Math.PI;
}
