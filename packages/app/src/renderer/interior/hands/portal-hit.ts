// SPDX-License-Identifier: MIT
// Direct viewport hit-testing against room portal cutouts (doors, openings, wall windows, entrances):
// clicking or hovering inside the open portal area selects the joint directly instead of falling through
// to the far wall behind it.
import * as api from '@drydock-soh/core/api';
import type { RoomId } from '../../../shared/interior-protocol';
import { col, dot, outlineLine, sub, toward } from '../../../shared/joint-math';
import { TEXT } from '../../../shared/text';
import type { InteriorDeps, Px } from '../deps';

export interface PortalHit {
  readonly link: string;
  readonly room: RoomId;
  readonly kind: api.RoomLink['kind'];
  readonly at: api.Vec3;
  readonly dist: number;
  readonly label: string;
}

const PORTAL_KINDS: ReadonlySet<api.RoomLink['kind']> = new Set(['door', 'opening', 'window', 'entrance']);

/** 2D point-in-polygon (ray casting). */
function inPoly2(x: number, y: number, poly: readonly api.Vec2[]): boolean {
  let inside = false;
  for (let i = 0, j = poly.length - 1; i < poly.length; j = i++) {
    const [xi, yi] = poly[i]!;
    const [xj, yj] = poly[j]!;
    if ((yi > y) !== (yj > y) && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi) inside = !inside;
  }
  return inside;
}

/** Human-readable name for a portal link ("Opening (Room 1 / Room 2)", etc.). */
function portalLabel(d: InteriorDeps, l: api.RoomLink): string {
  const T = TEXT.interior.links;
  const kindWord = T.kinds[l.kind as keyof typeof T.kinds] ?? l.kind;
  const rooms = d.host().companion.rooms?.rooms ?? {};
  const names = l.ends.map((e) => ('room' in e ? (rooms[e.room]?.name ?? e.room) : TEXT.interior.links.outside));
  if (names.length >= 2) return `${kindWord} (${names[0]} / ${names[1]})`;
  return names[0] ? `${kindWord} (${names[0]})` : kindWord;
}

/**
 * Casts the viewport ray at `px` against all wall portal cutouts (`door`, `opening`, `window`, `entrance`)
 * within `maxDistFt` of the camera. Returns the closest portal hit, or null.
 */
export function portalAt(d: InteriorDeps, px: Px, maxDistFt: number): PortalHit | null {
  const entry = d.host().companion.rooms;
  if (!entry) return null;
  const ray = d.ctx.view.viewport.ray(px);
  const origin: api.Vec3 = [ray.origin.x, ray.origin.y, ray.origin.z];
  const dir: api.Vec3 = [ray.direction.x, ray.direction.y, ray.direction.z];
  const floorZ = d.state.floor;

  let best: PortalHit | null = null;
  for (const [key, l] of Object.entries(entry.links)) {
    if (!PORTAL_KINDS.has(l.kind) || l.outline.length < 3) continue;
    const roomEnd = l.ends.find((e): e is Extract<api.LinkEnd, { room: string }> => 'room' in e);
    if (!roomEnd) continue;
    const roomRec = entry.rooms[roomEnd.room];
    if (!roomRec) continue;
    // Respect floor cut: skip portals that sit entirely on a higher clipped floor.
    if (floorZ !== null) {
      const row = d.state.row(roomEnd.room);
      if (row?.floorFt !== null && row?.floorFt !== undefined && row.floorFt > floorZ + 0.5) continue;
    }
    const worldAt = api.multiply(roomRec.frame, roomEnd.at);
    const o = col(worldAt, 3);
    const u = col(worldAt, 0);
    const v = col(worldAt, 1);
    const n = col(worldAt, 2);
    const denom = dot(dir, n);
    if (Math.abs(denom) < 1e-6) continue;
    const t = dot(sub(o, origin), n) / denom;
    if (t <= 0.05 || t > maxDistFt + 0.35) continue;
    if (best && t >= best.dist) continue;
    const hit = toward(origin, dir, t);
    const local = sub(hit, o);
    const pu = dot(local, u);
    const pv = dot(local, v);
    if (!inPoly2(pu, pv, outlineLine(l.outline))) continue;
    best = { link: key, room: roomEnd.room, kind: l.kind, at: hit, dist: t, label: portalLabel(d, l) };
  }
  return best;
}
