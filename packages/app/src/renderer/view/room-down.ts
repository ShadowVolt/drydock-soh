// SPDX-License-Identifier: MIT
// Which way is up for people, read from the walked parts themselves, each of which has one up of its own (OpenShoresMain@063e763
// src/lib/data/designs/auscparts.h:11874-11875, m_GravityType and m_GravityUp). So a cylinder, a ball and a twist answer as a cabin does, whether Drydock keeps
// the room or found it. Asked in the page: a part's answer is kept for as long as the part is.
import * as api from '@drydock-soh/core/api';
import { questions } from '@drydock-soh/core-rs';
import { cross, dot, sub, toward, unit } from '../../shared/joint-math';
import { onPageStart } from '../frame/page-parts';
import type { WalkBounds } from './walk';
import { rowOf } from './part-rows';

type V3 = api.Vec3;

/** The game's own kinds of gravity in a walked part. */
const ARTIFICIAL = 1;
const WEIGHTLESS = 2;
/** Two ups nearer than this are one: a degree. */
const SAME_UP = Math.cos(Math.PI / 180);
const SHIP_UP: V3 = [0, 0, 1];

/** By the part, which a step that leaves it alone keeps. */
const ups = new WeakMap<object, V3 | null>();

/** What is up in walked part `id`, of length 1; null for a weightless one, and for a part that is none. */
export function upIn(d: api.Design, id: number): V3 | null {
  if (rowOf(d, id)?.type !== api.PART_TYPES.RoomVoid) return null;
  const part = api.getPart(d, id);
  if (!part) return null;
  let up = ups.get(part);
  if (up === undefined) {
    const s = api.readSettings(part);
    const own = s.gravity === ARTIFICIAL && Array.isArray(s.gravity_up) ? unit(s.gravity_up as unknown as V3) : null;
    up = s.gravity === WEIGHTLESS ? null : (own ?? SHIP_UP);
    ups.set(part, up);
  }
  return up;
}

/**
 * How down goes in a room of these walked parts: the ship's way, another way that is one for all of it ('leans'), more than one ('turns'), or
 * nowhere ('none': weightless, or nobody walks there). A weightless middle doesn't count beside a floor.
 */
export type RoomDown = { readonly kind: 'ship' | 'leans'; readonly up: V3 } | { readonly kind: 'turns' | 'none' };

export function downOf(d: api.Design, parts: readonly number[]): RoomDown {
  let first: V3 | null = null;
  for (const id of parts) {
    const up = upIn(d, id);
    if (!up) continue;
    if (!first) first = up;
    else if (dot(first, up) < SAME_UP) return { kind: 'turns' };
  }
  if (!first) return { kind: 'none' };
  return { kind: first[2] >= SAME_UP ? 'ship' : 'leans', up: first };
}

// ------------------------------------------------------------------ floors

/** The walked part's shell in triangles, their fronts out of it; null for one without faces. */
export function shellOf(d: api.Design, id: number): readonly (readonly [V3, V3, V3])[] | null {
  const t = questions.topology({ design: d, companion: api.EMPTY_COMPANION }, id);
  if (!t?.triangles.length) return null;
  const at = (k: number): V3 => {
    const p = 3 * t.triangles[k]!;
    return [t.points[p]!, t.points[p + 1]!, t.points[p + 2]!];
  };
  const out = Array.from({ length: t.triangles.length / 3 }, (_, i) => [at(3 * i), at(3 * i + 1), at(3 * i + 2)] as const);
  // Which way round they go is told by the space they enclose, measured from a corner of it.
  const o = out[0]![0];
  const volume = out.reduce((n, [a, b, c]) => n + dot(sub(a, o), cross(sub(b, o), sub(c, o))), 0);
  return volume >= 0 ? out : out.map(([a, b, c]) => [a, c, b] as const);
}

/** A triangle of a shell is its floor when it looks this much against up. */
const FLOOR = 0.7;

/** The floor of a walked part, in triangles. */
export function floorOf(d: api.Design, id: number): readonly (readonly [V3, V3, V3])[] {
  const up = upIn(d, id);
  if (!up) return [];
  return (shellOf(d, id) ?? []).filter(([a, b, c]) => {
    const n = unit(cross(sub(b, a), sub(c, a)));
    return n !== null && dot(n, up) < -FLOOR;
  });
}

const areaOf = ([a, b, c]: readonly [V3, V3, V3]): number => Math.hypot(...cross(sub(b, a), sub(c, a))) / 2;
/** The middle of a floor by its area; null for none. */
export function middleOfFloor(floor: readonly (readonly [V3, V3, V3])[]): V3 | null {
  let [x, y, z, all] = [0, 0, 0, 0];
  for (const t of floor) {
    const k = areaOf(t);
    x += (k * (t[0][0] + t[1][0] + t[2][0])) / 3;
    y += (k * (t[0][1] + t[1][1] + t[2][1])) / 3;
    z += (k * (t[0][2] + t[1][2] + t[2][2])) / 3;
    all += k;
  }
  return all > 0 ? [x / all, y / all, z / all] : null;
}

// ------------------------------------------------------------------ standing there

/** How far off a drawn surface the walked part over it is looked for: the walked space starts a little inside the walls. */
const OFF_FT = [0.5, 1.5, 3] as const;
const PEOPLE = ['room'] as const;
/** So far over the floor somebody's feet are asked about. */
const OVER_FEET_FT = 1;

/** The walked part that somebody at `p` is in, the first the game finds; null for none. */
export const walkedAt = (d: api.Design, p: V3): number | null => api.voidContaining(d, p, null, PEOPLE);

/**
 * Where somebody who stands is for the game, when their eyes say something else: a platform's own gravity may end under them, and what is round their head is the room it stands in. A
 * little over their feet then; null where head and feet are in one space, and where nobody can be at their feet.
 */
export function placeOverFeet(d: api.Design, feet: { readonly at: V3; readonly up: V3 } | null, eye: V3 | null): V3 | null {
  if (!feet || !eye) return null;
  const low = toward(feet.at, feet.up, OVER_FEET_FT);
  const at = walkedAt(d, low);
  return at !== null && at !== walkedAt(d, eye) ? low : null;
}

/** What is up on the surface at `p` with its normal; undefined where nobody walks, or without weight: the ship's up holds there. */
export function upOver(d: api.Design, p: V3, normal: V3): V3 | undefined {
  for (const off of OFF_FT) {
    const id = walkedAt(d, toward(p, normal, off));
    if (id !== null) return leaning(upIn(d, id));
  }
  return undefined;
}
/** An up that isn't the ship's; the camera needs no other word for that one. */
const leaning = (up: V3 | null): V3 | undefined => (up && up[2] < 1 - 1e-9 ? up : undefined);

/** How high over the floor somebody is asked about while they walk: a sill or a step isn't in their way. */
const KNEE_FT = 1.5;
/** One steps up or down this much at most. */
const STEP_FT = 2;

/**
 * Where a person can go by the walked parts alone, whatever up is there: on along the floor, over from one part to the next with its own up, and
 * no farther than the walked space goes. `now`: the design as it is at each step; `up`: what is up where they begin.
 */
export function walkedBounds(now: () => api.Design, up: V3): WalkBounds {
  /** The feet on the floor under a place at knee height; null where nobody can be. */
  const land = (d: api.Design, knee: V3): V3 | null => {
    const id = walkedAt(d, knee);
    if (id === null) return null;
    const there = upIn(d, id) ?? up;
    const high = api.heightAboveFloor(d, knee, null, there);
    if (Math.abs(high - KNEE_FT) > STEP_FT) return null;
    up = there;
    return toward(knee, there, -high);
  };
  return {
    step(from, to) {
      const d = now();
      const at = walkedAt(d, toward(from, up, KNEE_FT));
      if (at !== null) up = upIn(d, at) ?? up;
      const by = sub(to, from);
      const n = Math.max(1, Math.ceil(Math.hypot(...by)));
      let feet = from;
      for (let i = 0; i < n; i++) {
        const next = land(d, toward(toward(feet, by, 1 / n), up, KNEE_FT));
        if (!next) break;
        feet = next;
      }
      return feet;
    },
    upAt(feet) {
      const d = now();
      for (const off of OFF_FT) {
        for (const way of [up, SHIP_UP]) {
          const id = walkedAt(d, toward(feet, way, off));
          const there = id === null ? null : upIn(d, id);
          if (there) return (up = there);
        }
      }
      return up;
    },
  };
}

onPageStart((ctx) => {
  ctx.moves.upOn = (p, normal) => upOver(ctx.session.host.design, p, normal);
});
