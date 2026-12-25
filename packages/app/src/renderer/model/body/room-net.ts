// SPDX-License-Identifier: MIT
// The room whose walls a part shows, for edit mode: the record of the room is where its net is kept, and no drawing in the companion stands for it (the core's
// interior/body_room.rs). And which of its areas stand between the viewer and the room, as those look into it: they are neither drawn nor picked.
import type * as api from '@drydock-soh/core/api';
import type { Topology } from '../../../shared/packed-topology';
import type { ElementMode } from '../edit-selection';

export interface KeptRoom {
  readonly key: string;
  readonly record: api.RoomRecord;
}

/** Whether an owned part shows a room's walls and is still Drydock's. A room without any has the small part that carries its light. */
const shows = (p: api.OwnedPart): boolean => (p.job === 'surfaces' || p.job === 'light') && p.part !== null && p.whose === 'drydock';

/** The Room part that stands for a room; null where all of it is the user's own. */
export function roomPartOf(r: api.RoomRecord): number | null {
  const all = r.parts.filter(shows);
  return (all.find((p) => p.job === 'surfaces') ?? all[0])?.part ?? null;
}

/** The room whose walls part `part` shows, one that has a net: drawn as an outline or a path, or a body already. */
export function keptRoomOf(c: api.Companion, part: number): KeptRoom | null {
  for (const [key, record] of Object.entries(c.rooms?.rooms ?? {})) {
    if (!record.parts.some((p) => p.part === part && shows(p))) continue;
    const { kind } = record.seen;
    return kind === 'pieces' || kind === 'run' || kind === 'body' ? { key, record } : null;
  }
  return null;
}

/** Where the viewer is: at a place, or far off in a direction (an orthographic view), the way from the ship to them. */
export type Viewer = { readonly at: api.Vec3 } | { readonly toward: api.Vec3 };

/** What of a room's body is between the viewer and the room. */
export interface NearAreas {
  readonly areas: ReadonlySet<number>;
  /** Whether nothing of an element belongs to an area that is seen. */
  isNear(mode: ElementMode, i: number): boolean;
  /** The same for the same areas. */
  readonly key: string;
}

/** The areas all of whose triangles turn their backs to the viewer, with the lines and points that belong to no other. `view`: what `t` was made of. */
export function nearAreas(t: Topology, view: api.BodyView, from: Viewer): NearAreas {
  const seen = new Set<number>();
  const p = view.positions;
  for (let k = 0; k < view.area.length; k++) {
    const area = view.area[k]!;
    if (seen.has(area)) continue;
    const o = 9 * k;
    const [ux, uy, uz] = [p[o + 3]! - p[o]!, p[o + 4]! - p[o + 1]!, p[o + 5]! - p[o + 2]!];
    const [vx, vy, vz] = [p[o + 6]! - p[o]!, p[o + 7]! - p[o + 1]!, p[o + 8]! - p[o + 2]!];
    // Triangles are wound as a part's are, clockwise from the side they show.
    const n = [vy * uz - vz * uy, vz * ux - vx * uz, vx * uy - vy * ux] as const;
    const w = 'at' in from ? [from.at[0] - p[o]!, from.at[1] - p[o + 1]!, from.at[2] - p[o + 2]!] : from.toward;
    if (n[0] * w[0]! + n[1] * w[1]! + n[2] * w[2]! > 0) seen.add(area);
  }
  const areas = new Set(t.faces.flatMap((_, f) => (seen.has(f) ? [] : [f])));
  const [points, lines] = [new Set<number>(), new Set<string>()];
  const line = (a: number, b: number): string => (a < b ? `${a} ${b}` : `${b} ${a}`);
  for (const f of seen) t.faces[f]?.forEach((a, i, ring) => (points.add(a), lines.add(line(a, ring[(i + 1) % ring.length]!))));
  return {
    areas,
    key: [...areas].join(),
    isNear: (mode, i) => (mode === 'faces' ? areas.has(i) : mode === 'points' ? !points.has(i) : !lines.has(line(...(t.edges[i]! as [number, number])))),
  };
}

/** Where these ids are in `all`, the ids of a net's lines or areas as they are drawn, without what stands between the viewer and the room: a loop takes what is seen. */
export function seenOf(all: ArrayLike<number>, ids: readonly number[], mode: 'edges' | 'faces', near: Pick<NearAreas, 'isNear'> | null): number[] {
  const on = new Set(ids);
  return Array.from(all).flatMap((id, i) => (on.has(id) && !near?.isNear(mode, i) ? [i] : []));
}
