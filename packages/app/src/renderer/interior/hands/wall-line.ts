// SPDX-License-Identifier: MIT
// Where on a wall a pull begins. A press takes a stretch about the pointer, and that stretch catches with its middle: on the middle of the wall, in line with an opening, and in line
// with the corners and wall middles of the rooms round it. It is worked out while the pointer rests, so what lights up is what a press takes. All of it is read from the records.
import * as api from '@drydock-soh/core/api';
import { roomRefOf } from '../../../shared/interior-protocol';
import type { InteriorDeps, Px } from '../deps';
import { column, dot, minus, placed, plus, pxBetween, size } from '../draw';
import { CATCH_PX } from '../snaps';
import { roomOfGrab } from './held';
import { anchorsOf } from './rooms-place';

export type WallCatch = 'middle' | 'opening' | 'room';
type Line = readonly [api.Vec3, api.Vec3];
/** The places of a wall that a pull can begin at, as lines up the wall, and the one it has. */
export interface WallMarks {
  readonly caught: { readonly on: WallCatch; readonly line: Line } | null;
  readonly near: readonly Line[];
}

/** The middle and the openings catch from farther off than the many corners do. */
const FAR_PX = CATCH_PX * 1.75;
/** A catch never takes the stretch farther than this along the wall, however far off it is seen from. */
const MOST_FT = 6;
/** Rooms farther off than this don't count, and lines nearer to the pointer than this are shown. */
const ROUND_FT = 60;
const SHOWN_PX = 110;
/** What is within this of a place is in it. */
const SAME_FT = 0.02;

/** The openings of the ship, by the places their links are recorded at. */
function openings(d: InteriorDeps): readonly api.Vec3[] {
  const e = d.host().companion.rooms;
  return Object.values(e?.links ?? {}).flatMap((l) => l.ends.slice(0, 1).flatMap((end) => {
    const r = 'room' in end ? e!.rooms[end.room] : undefined;
    return r && 'at' in end ? [placed(r.frame, column(end.at as api.Mat4, 3))] : [];
  }));
}

/** `g`, a stretch of a wall about the pointer at `px`, with its middle where it catches; `free`: it doesn't. Null for a thing that has no such places. */
export function linedUp(d: InteriorDeps, g: api.Grab, px: Px, free: boolean): { readonly grab: api.Grab; readonly marks: WallMarks } | null {
  const [foot, head] = g.lines;
  if (g.held !== 'wall' || g.whole || /^(a\d+|hull)$/.test(g.of) || foot?.length !== 2 || head?.length !== 2) return null;
  const [from, to] = g.stretch;
  const way = minus(foot[1]!, foot[0]!);
  const long = size(way);
  if (long < SAME_FT || Math.abs(long - (to - from)) > SAME_FT) return null;
  const v = d.ctx.view.viewport;
  const dir = plus([0, 0, 0], way, 1 / long);
  const up = minus(head[1]!, head[0]!);
  /** The wall's line at `t`, which counts from its middle. */
  const lineAt = (t: number): Line => {
    const k = (t - from) / long;
    return [plus(foot[0]!, way, k), plus(head[0]!, up, k)];
  };
  const along = (p: api.Vec3): number => from + dot(minus(p, foot[0]!), dir);
  const here = along(g.at);
  const places: { readonly t: number; readonly on: WallCatch }[] = [{ t: 0, on: 'middle' }];
  const add = (p: api.Vec3, on: WallCatch): void => {
    if (size(minus(p, g.at)) > ROUND_FT) return;
    const t = along(p);
    if (!places.some((x) => Math.abs(x.t - t) < SAME_FT)) places.push({ t, on });
  };
  for (const p of openings(d)) add(p, 'opening');
  for (const id of Object.keys(d.host().companion.rooms?.rooms ?? {})) for (const p of anchorsOf(d, id)) add(p, 'room');

  const pxTo = (t: number): number => {
    const p = plus(g.at, dir, t - here);
    return v.inFront(p) ? pxBetween(v.project(p), px) : Infinity;
  };
  /** The stretch with its middle at `t`; null where a corner or an opening is in its way, which the core says by giving another. */
  const about = (t: number): api.Grab | null => {
    if (Math.abs((from + to) / 2 - t) < SAME_FT) return g;
    try {
      const got = api.roomGrab(d.host().design, d.host().companion, {
        at: plus(g.at, dir, t - here), toward: [-g.out[0], -g.out[1], -g.out[2]], nearFt: 0, room: roomRefOf(roomOfGrab(g)), ...(g.space ? { space: g.space } : {}),
      });
      return got && got.held === 'wall' && got.of === g.of && Math.abs((got.stretch[0] + got.stretch[1]) / 2 - t) < SAME_FT ? got : null;
    } catch {
      return null;
    }
  };
  const seen = places.map((p) => ({ ...p, px: pxTo(p.t) })).filter((p) => p.px < SHOWN_PX || p.on === 'middle').sort((a, b) => a.px - b.px);
  const near = seen.map((p) => lineAt(p.t));
  if (!free) {
    // Of what is in reach the middle comes first, then openings.
    const reach = seen.filter((p) => p.px <= (p.on === 'room' ? CATCH_PX : FAR_PX) && Math.abs(p.t - here) <= MOST_FT);
    const rank: readonly WallCatch[] = ['middle', 'opening', 'room'];
    for (const p of reach.sort((a, b) => rank.indexOf(a.on) - rank.indexOf(b.on) || a.px - b.px)) {
      const got = about(p.t);
      if (got) return { grab: { ...got, at: g.at, ...(g.space ? { space: g.space } : {}) }, marks: { caught: { on: p.on, line: lineAt(p.t) }, near } };
    }
  }
  return { grab: g, marks: { caught: null, near } };
}
