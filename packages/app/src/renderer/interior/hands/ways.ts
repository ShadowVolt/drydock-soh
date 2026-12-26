// SPDX-License-Identifier: MIT
// From the pointer to how far a thing is pulled. A surface goes along its arrow, an edge the way of its own that the pointer went, a floor in its plane, the end of a hallway in
// the plane of its floor or an upright one, the middle of one bends it, and the ring twists it. Everything is worked out from the press, never from the place before.
import type * as api from '@drydock-soh/core/api';
import { TEXT } from '../../../shared/text';
import type { InteriorDeps, Mods, Px } from '../deps';
import { alongRay, cross, dot, meet, minus, plus, size } from '../draw';
import { levelSurface, type LevelSurface } from '../level-surface';
import { stepIn } from '../look/scale';
import { snapShape } from '../place-tool';
import type { Snapper } from '../snaps';

/** Where a pull is, and what it caught there, in words. */
export interface Pulled {
  readonly to: api.PullTo;
  readonly caught: string | null;
  /** The plane it goes in, in words, where the thing could go in another as well. */
  readonly plane?: string;
  /** What it caught takes it this much farther, off the way that the pointer goes; a typed length does without. */
  readonly lift?: api.Vec3;
}
/** Null where the pointer says nothing, as over the horizon. */
export type Way = (px: Px, mods: Mods) => Pulled | null;

/** What is held, and the place on it that was pressed. */
export interface Hold {
  readonly grab: api.Grab;
  readonly at: api.Vec3;
  /** By the ring round a hallway's end. */
  readonly ring?: boolean;
}

/** A way a thing can go. */
interface Line {
  readonly dir: api.Vec3;
  readonly snap: 'side' | 'height';
  /** It bends by this one of `bendDeg`, and doesn't go anywhere. */
  readonly bend?: 0 | 1;
}

/** Drawn shorter than this share of its length, a way points at the eye: the pointer goes by up and down then. */
const AT_THE_EYE = 0.25;
/** The pointer has gone this far before it says which way an edge goes, and another way takes over only when it fits this much better. */
const FIRST_PX = 4;
const STAYS = 1.4;
/** A way that fits the pointer by this share of the best one fits it as well. */
const AS_WELL = 0.95;
/** Turns catch at each of these, within so many degrees; a bend that nearly closes catches where it does. */
const TURN_STEP = 15;
const TURN_NEAR = 2.5;
const CLOSES_FROM = 345;
/** The end of a hallway goes straight on until it is pulled to the side by more than this share of the way ahead. */
const STRAIGHT = 0.36;
/** The pointer has gone this far before it says which plane an end goes in. */
const PLANE_PX = 8;
/** Up on the screen has to fit this much better than the ways along the floor. */
const UP_FITS = 1.15;
/** Seen flatter than this the floor is no plane to pull in; and the plane across a hallway is taken unless the one along it is seen this much better. */
const FLOOR_SEEN = 0.1;
const ACROSS_FIRST = 1.75;
/** Degrees that a pixel turns a ring that is seen edge on. */
const EDGE_ON_DEG = 0.5;

const NOWHERE: api.Vec3 = [0, 0, 0];
const words = (): typeof TEXT.interior.hands.caught => TEXT.interior.hands.caught;

/** Floor-arrow grabs tagged for vertical floor elevation pulls (without adding extra keys to the wire Grab). */
const FLOOR_HEIGHT_GRABS = new WeakSet<api.Grab>();

/** Tags a copy of a floor Grab as a vertical floor-elevation pull handle. */
export function markFloorHeight(g: api.Grab): api.Grab {
  const copy: api.Grab = { ...g };
  FLOOR_HEIGHT_GRABS.add(copy);
  return copy;
}

/** Whether a Grab came from the vertical floor-elevation arrow rather than the floor surface itself. */
export function isFloorHeightGrab(g: Pick<api.Grab, 'held' | 'out' | 'up'>): boolean {
  return FLOOR_HEIGHT_GRABS.has(g as api.Grab);
}

/** The ways of its own that a thing goes. A floor and the end of a hallway go in a plane, and have these for a typed length alone. */
export function linesOf(g: Pick<api.Grab, 'held' | 'out' | 'up'>): readonly Line[] {
  const { held, out, up } = g;
  if (held === 'floor' && isFloorHeightGrab(g)) return [{ dir: up, snap: 'height' }];
  switch (held) {
    case 'ceiling':
      return [{ dir: up, snap: 'height' }];
    case 'edge':
    case 'end':
    // Along the floor the landing, up and down the slope.
    case 'break':
      return [{ dir: out, snap: 'side' }, { dir: up, snap: 'height' }];
    case 'rim':
      return [{ dir: up, snap: 'height' }, { dir: cross(up, out), snap: 'side' }];
    case 'middle':
      return [{ dir: out, snap: 'side', bend: 0 }, { dir: up, snap: 'height', bend: 1 }];
    default:
      return [{ dir: out, snap: 'side' }];
  }
}

/** How a foot of `dir` at `at` is drawn: which way on the screen, and how long beside a foot across. */
function drawn(d: InteriorDeps, at: api.Vec3, dir: api.Vec3): { readonly way: Px; readonly share: number } {
  const v = d.ctx.view.viewport;
  const far = 20;
  const [a, b] = [v.project(at), v.project(plus(at, dir, far * v.feetPerPixelAt(at)))];
  const [x, y] = [b[0] - a[0], b[1] - a[1]];
  const l = Math.hypot(x, y);
  return { way: l > 0 ? [x / l, y / l] : [0, -1], share: l / far };
}

/** How far along `dir` the pointer went from `from` to `px`, in feet. */
export function gone(d: InteriorDeps, at: api.Vec3, dir: api.Vec3, from: Px, px: Px): number {
  const up = (from[1] - px[1]) * d.ctx.view.viewport.feetPerPixelAt(at);
  if (drawn(d, at, dir).share < AT_THE_EYE) return up;
  const [a, b] = [alongRay(d, from, at, dir), alongRay(d, px, at, dir)];
  return a === null || b === null ? up : b - a;
}

/** `ft` on a step that can be told from its neighbors on the screen: of a foot or of a meter, as the window has it. */
export function stepped(d: InteriorDeps, at: api.Vec3, ft: number): number {
  const step = stepIn(d.ctx.view.viewport.feetPerPixelAt(at), d.ctx.units());
  return Math.round(ft / step) * step;
}

/** A turn that caught, or as it is. */
export function turnAt(deg: number, snaps: boolean): { readonly deg: number; readonly caught: string | null } {
  if (!snaps) return { deg, caught: null };
  const step = Math.round(deg / TURN_STEP) * TURN_STEP;
  return step !== 0 && Math.abs(step - deg) <= TURN_NEAR ? { deg: step, caught: words().turn(Math.abs(step)) } : { deg, caught: null };
}

/** A turn this near to upright, on its side or upside down goes there, whatever step is nearer. */
const STANDS_NEAR = 4;
/** What is within this of a way counts as that way. */
const SAME_WAY = 1e-6;

/** The turns about the unit `axis` that leave a room whose up is `up` upright, on its side or upside down in the ship, in degrees from 0 on, each with its word. */
export function standsAt(up: api.Vec3, axis: api.Vec3): readonly { readonly deg: number; readonly caught: string }[] {
  // How high its up points at an angle t is a·cos t + b·sin t + c.
  const c = dot(axis, up) * axis[2];
  const [a, b] = [up[2] - c, cross(axis, up)[2]];
  const r = Math.hypot(a, b);
  if (r < SAME_WAY) return [];
  const peak = (Math.atan2(b, a) * 180) / Math.PI;
  const t = words();
  const side = Math.abs(c) <= r ? (Math.acos(-c / r) * 180) / Math.PI : null;
  return [
    ...(c + r > 1 - SAME_WAY ? [{ deg: peak, caught: t.upright }] : []),
    ...(c - r < SAME_WAY - 1 ? [{ deg: peak + 180, caught: t.upsideDown }] : []),
    ...(side === null ? [] : [peak + side, peak - side].map((deg) => ({ deg, caught: t.onSide }))),
  ];
}

/** A turn of a room whose up was `up`: it catches where the room stands upright, on its side or upside down, and else at the steps that bends catch at. */
export function roomTurnAt(deg: number, up: api.Vec3, axis: api.Vec3, snaps: boolean): { readonly deg: number; readonly caught: string | null } {
  if (!snaps) return { deg, caught: null };
  let best: { readonly deg: number; readonly caught: string } | null = null;
  for (const s of standsAt(up, axis)) {
    // The same place, as many whole turns on as the pointer went.
    const there = s.deg + 360 * Math.round((deg - s.deg) / 360);
    const step = Math.round(there / TURN_STEP) * TURN_STEP;
    const to = Math.abs(there - step) < 1e-6 ? step : there;
    if (Math.abs(to - deg) <= STANDS_NEAR && (!best || Math.abs(to - deg) < Math.abs(best.deg - deg))) best = { deg: to, caught: s.caught };
  }
  return best ?? turnAt(deg, true);
}

/** How many degrees a leg bends whose middle is pulled `h` feet aside, `half` its length: a half circle where the middle is as far out as that, and closed where it is as far as it is long. */
export function bendOf(h: number, half: number): number {
  const k = Math.abs(h) / Math.max(half, 1e-6);
  const deg = k <= 1 ? (4 * Math.atan(k) * 180) / Math.PI : Math.min(360, 180 * k);
  return h < 0 ? -deg : deg;
}

const caughtOn = (kind: api.SnapKind): string => {
  const t = words();
  return kind === 'floor' ? t.floor : kind === 'hull' ? t.hull : kind === 'center' ? t.middle : t.wall;
};

/** One straight way, caught or on a step. */
function straight(d: InteriorDeps, snapper: Snapper, at: api.Vec3, l: Line, ft: number, mods: Mods): Pulled {
  const s = snapper.along(plus(at, l.dir, ft), l.dir, l.snap, mods);
  const go = s ? ft + s.byFt : snapper.on(mods) && !mods.shift ? stepped(d, at, ft) : ft;
  return { to: { by: plus(NOWHERE, l.dir, go) }, caught: s ? caughtOn(s.kind) : null };
}

/** Along whichever of its ways the pointer went. */
function byLines(d: InteriorDeps, { grab, at }: Hold, from: Px, snapper: Snapper): Way {
  const all = linesOf(grab);
  const half = (grab.stretch[1] - grab.stretch[0]) / 2;
  let now = 0;
  let chosen = false;
  return (px, mods) => {
    const went: Px = [px[0] - from[0], px[1] - from[1]];
    if (all.length > 1 && Math.hypot(...went) >= FIRST_PX) {
      const seen = all.map((l) => drawn(d, at, l.dir));
      const shares = seen.map((s) => s.share);
      const fits = seen.map((s) => (s.share < AT_THE_EYE ? 0 : Math.abs(went[0] * s.way[0] + went[1] * s.way[1])));
      // Two that go the same way on the screen, as up and away do from before a wall: the one that is seen better.
      const well = Math.max(...fits) * AS_WELL;
      const best = fits.reduce((b, f, i) => (f >= well && (fits[b]! < well || shares[i]! > shares[b]!) ? i : b), 0);
      if (!chosen || fits[best]! > fits[now]! * STAYS) now = best;
      chosen = true;
    }
    const l = all[now]!;
    const ft = gone(d, at, l.dir, from, px);
    if (l.bend === undefined) return straight(d, snapper, at, l, ft, mods);
    const raw = bendOf(ft, half);
    const closes = snapper.on(mods) && Math.abs(raw) >= CLOSES_FROM;
    const turn = closes ? { deg: Math.sign(raw) * 360, caught: words().ends } : turnAt(raw, snapper.on(mods));
    return { to: { bendDeg: l.bend === 0 ? [turn.deg, 0] : [0, turn.deg] }, caught: turn.caught };
  };
}

/** The planes that the end of a hallway goes in. */
type Plane = keyof typeof TEXT.interior.hands.plane;

/**
 * The end of a hallway: over its floor, straight on or to the side with a bend, or up and down with one of the two. A pointer has two ways to go and the end three, so the
 * first way of the pointer tells the plane, and the line says which it is: up on the screen, where that is no way along the floor, takes the upright plane that is seen best,
 * across the hallway before the one along it. Back where it was pressed another can be begun.
 */
function byEnd(d: InteriorDeps, { grab, at }: Hold, from: Px, snapper: Snapper): Way {
  const { out, up } = grab;
  const side = cross(up, out);
  const ray = d.ctx.view.viewport.ray(from).direction;
  const seen = (normal: api.Vec3): number => Math.abs(dot([ray.x, ray.y, ray.z], normal));
  const upright: Plane = seen(out) * ACROSS_FIRST >= seen(side) ? 'across' : 'along';
  // (u, v) is ahead and to the left, to the left and up, ahead and up.
  const planes: Readonly<Record<Plane, LevelSurface>> = { floor: levelSurface({ at, up, x: out }), across: levelSurface({ at, up: out, x: side }), along: levelSurface({ at, up: cross(out, up), x: out }) };
  const width = grab.stretch[1] - grab.stretch[0];
  const foot = grab.lines[0]?.length ? plus(plus(NOWHERE, grab.lines[0][0]!, 0.5), grab.lines[0].at(-1)!, 0.5) : at;

  /** How well the pointer's way fits one of the end's. */
  const fits = (went: Px, dir: api.Vec3): number => {
    const s = drawn(d, at, dir);
    return s.share < AT_THE_EYE ? 0 : Math.abs(went[0] * s.way[0] + went[1] * s.way[1]) / Math.hypot(...went);
  };
  const planeFor = (went: Px): Plane => {
    if (seen(up) < FLOOR_SEEN) return upright;
    return fits(went, up) > Math.max(fits(went, out), fits(went, side)) * UP_FITS ? upright : 'floor';
  };

  const overFloorTo = (ahead: number, aside: number, mods: Mods): Pulled => {
    const on = planes.floor;
    if (snapper.on(mods) && Math.abs(aside) <= Math.max(width / 2, Math.abs(ahead) * STRAIGHT)) return straight(d, snapper, at, { dir: out, snap: 'side' }, ahead, mods);
    // By the middle of the end, wherever on it the pointer took hold.
    const [ua, ub] = on.toLevel(foot).uv;
    const s = snapper.onLevel(on, [ahead + ua, aside + ub], mods);
    // Else in line to the side alone.
    const line = s ? null : snapper.along(on.toShip([ahead + ua, aside + ub]), side, 'side', mods);
    const go = snapper.on(mods) && !mods.shift ? stepped(d, at, ahead) : ahead;
    const to = s ? ([s.uv[0] - ua, s.uv[1] - ub] as const) : line ? ([go, aside + line.byFt] as const) : (snapper.on(mods) && !mods.shift ? ([stepped(d, at, ahead), stepped(d, at, aside)] as const) : ([ahead, aside] as const));
    return { to: { by: minus(on.toShip([to[0], to[1]]), on.toShip([0, 0])) }, caught: s ? caughtOn(s.kind) : line ? caughtOn(line.kind) : null };
  };
  const upTo = (level: number, high: number, mods: Mods): Pulled => {
    const dir = upright === 'across' ? side : out;
    // Straight up until it is pulled aside in earnest: a corner needs half its width.
    const none = snapper.on(mods) && Math.abs(level) <= Math.max(upright === 'across' ? width / 2 : 0, Math.abs(high) * STRAIGHT);
    const a = none ? null : straight(d, snapper, at, { dir, snap: 'side' }, level, mods);
    // By its floor, which is what comes level with another.
    const b = straight(d, snapper, plus(foot, a?.to.by ?? NOWHERE), { dir: up, snap: 'height' }, high, mods);
    return { to: { by: plus(a?.to.by ?? NOWHERE, b.to.by!) }, caught: b.caught ?? a?.caught ?? null };
  };

  let plane: Plane | null = null;
  return (px, mods) => {
    const went: Px = [px[0] - from[0], px[1] - from[1]];
    if (Math.hypot(...went) < PLANE_PX) {
      if (Math.hypot(...went) < FIRST_PX) plane = null;
      if (plane === null) return { to: { by: NOWHERE }, caught: null };
    }
    plane ??= planeFor(went);
    const [start, uv] = [meet(d, planes[plane], from), meet(d, planes[plane], px)];
    if (!start || !uv) return null;
    const [u, v] = [uv[0] - start[0], uv[1] - start[1]];
    return { ...(plane === 'floor' ? overFloorTo(u, v, mods) : upTo(u, v, mods)), plane: TEXT.interior.hands.plane[plane] };
  };
}

/** A room over its floor, by the place that was pressed, so that it stays under the pointer. `anchors`: its places that look for something to catch on. */
export function overFloor(d: InteriorDeps, at: api.Vec3, up: api.Vec3, anchors: readonly api.Vec3[], from: Px, snapper: Snapper): Way | null {
  const across = cross(Math.abs(up[2]) < 0.9 ? [0, 0, 1] : [0, 1, 0], up);
  const x = plus(NOWHERE, across, 1 / size(across));
  const carry: LevelSurface = levelSurface({ at, up, x });
  const start = meet(d, carry, from);
  if (!start) return null;
  // They catch on the floor they stand on, not at the height that was pressed.
  const floor = levelSurface({ at: anchors[0] ?? at, up, x });
  const by = (uv: api.Vec2): api.Vec3 => minus(carry.toShip(uv), carry.toShip(start));
  return (px, mods) => {
    const uv = meet(d, carry, px);
    if (!uv) return null;
    const went = by(uv);
    const s = snapShape(snapper, floor, anchors.map((q) => floor.toLevel(plus(q, went)).uv), mods);
    const caught = s[0] !== 0 || s[1] !== 0;
    const [u, v] = [uv[0] - start[0], uv[1] - start[1]];
    const free = !snapper.on(mods) || mods.shift;
    const to: api.Vec2 = caught ? [uv[0] + s[0], uv[1] + s[1]] : free ? uv : [start[0] + stepped(d, at, u), start[1] + stepped(d, at, v)];
    return { to: { by: by(to) }, caught: caught ? words().wall : null };
  };
}

/** Round a hallway's end, about the way it goes. */
function byRing(d: InteriorDeps, { grab, at }: Hold, from: Px, snapper: Snapper): Way {
  const on = levelSurface({ at, up: grab.out, x: grab.up });
  const angle = (px: Px): number | null => {
    const uv = meet(d, on, px);
    return uv && Math.hypot(...uv) > 1e-6 ? (Math.atan2(uv[1], uv[0]) * 180) / Math.PI : null;
  };
  let last = angle(from);
  const flat = last === null;
  let turned = 0;
  return (px, mods) => {
    const now = flat ? null : angle(px);
    if (flat) turned = (px[0] - from[0]) * EDGE_ON_DEG;
    else if (now === null) return null;
    else {
      // The shorter way round from the last place, so that it can go past half a turn.
      turned += ((((now - last! + 180) % 360) + 360) % 360) - 180;
      last = now;
    }
    const t = turnAt(turned, snapper.on(mods));
    return { to: { turnDeg: t.deg }, caught: t.caught };
  };
}

/** The way of what is held; `anchors` are its room's places, for a floor. Null: nothing to go by from this side. */
export function wayOf(d: InteriorDeps, hold: Hold, anchors: readonly api.Vec3[], from: Px, snapper: Snapper): Way | null {
  if (hold.ring) return byRing(d, hold, from, snapper);
  if (hold.grab.held === 'floor' && isFloorHeightGrab(hold.grab)) {
    const line: Line = { dir: hold.grab.up, snap: 'height' };
    return (px, mods) => {
      const ft = gone(d, hold.at, line.dir, from, px);
      const p = straight(d, snapper, hold.at, line, ft, mods);
      return { ...p, to: { ...p.to, as: 'height' } };
    };
  }
  if (hold.grab.held === 'floor') return overFloor(d, hold.at, hold.grab.up, anchors, from, snapper);
  if (hold.grab.held === 'end') return byEnd(d, hold, from, snapper);
  return byLines(d, hold, from, snapper);
}

/** Whether a pull of this is none. */
export function still(to: api.PullTo): boolean {
  return (!to.by || size(to.by) < 1e-4) && Math.abs(to.turnDeg ?? 0) < 1e-3 && (!to.bendDeg || Math.hypot(...to.bendDeg) < 1e-3);
}

/** `to` with an amount typed in the pointer's place: the way the pointer went, or out before it went anywhere. A minus turns it round. */
export function typedTo(g: Pick<api.Grab, 'held' | 'out' | 'up'>, to: api.PullTo, typed: number | null): api.PullTo {
  if (typed === null) return to;
  if (to.turnDeg !== undefined) return { ...to, turnDeg: (to.turnDeg < 0 ? -1 : 1) * typed };
  if (to.bendDeg) {
    const [a, b] = to.bendDeg;
    return { ...to, bendDeg: Math.abs(b) > Math.abs(a) ? [0, (b < 0 ? -1 : 1) * typed] : [(a < 0 ? -1 : 1) * typed, 0] };
  }
  const by = to.by ?? NOWHERE;
  const l = size(by);
  return { ...to, by: l < 1e-6 ? plus(NOWHERE, linesOf(g)[0]!.dir, typed) : plus(NOWHERE, by, typed / l) };
}
