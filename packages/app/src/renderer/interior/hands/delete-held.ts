// SPDX-License-Identifier: MIT
// What Delete takes while a thing of a room is picked, and not the room: an opening goes by its rim, a platform by its floor, and it, a bay or a raised floor while it is what was
// just pulled out. A plain wall or floor is no thing by itself, so nothing goes, and the status bar says how the room is picked.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../../shared/text';
import type { InteriorDeps } from '../deps';
import { plus } from '../draw';
import { commitJoint, linkRecord } from '../joint-record';
import { commitRooms, inTurn } from '../room-edits';
import { bothSides } from './both-sides';
import { linkOf, roomOfGrab, type Added } from './held';
import { recordOf } from './rooms-place';

/** Farther down than any raised floor is high: the core stops at the floor beside it. */
const DOWN_FT = 10_000;

/** A room's record by what a grab names it by: one that was just taken over still goes by the number of a part. */
const recordFor = (d: InteriorDeps, room: api.RoomRef): api.RoomRecord | undefined =>
  typeof room === 'string' ? recordOf(d, room) : Object.values(d.host().companion.rooms?.rooms ?? {}).find((r) => r.parts.some((p) => p.part === room));

/** The pieces that a room's two spaces are made of, by name; null for a room with no record. */
export function piecesNow(d: InteriorDeps, room: api.RoomRef): Added | null {
  const r = recordFor(d, room);
  return r ? { seen: namesIn(r.seen), walked: namesIn(r.walked) } : null;
}
const piecesOf = (s: api.RoomRecord['walked']): readonly api.Piece[] => (s !== null && typeof s === 'object' && s.kind === 'pieces' ? s.pieces : []);
const namesIn = (s: api.RoomRecord['walked']): readonly string[] => piecesOf(s).map((p) => p.id);

/** A room's shape without these pieces; null where one of its spaces would have none left, or has none of them. */
function without(r: api.RoomRecord, gone: Added): api.SpaceShape | null {
  const left = (s: api.RoomRecord['walked'], names: readonly string[]): api.Space => ({ kind: 'pieces', pieces: piecesOf(s).filter((p) => !names.includes(p.id)) });
  const [seen, walked] = [left(r.seen, gone.seen), left(r.walked, gone.walked)];
  if ((!gone.seen.length && !gone.walked.length) || (gone.seen.length && !piecesOf(seen).length) || (gone.walked.length && !piecesOf(walked).length)) return null;
  return { seen: gone.seen.length ? seen : r.seen, ...(gone.walked.length ? { walked } : {}) };
}

/** Delete with a thing of a room picked: true when it is dealt with, and false when no thing is, so that what is picked is the rooms. */
export function deleteHeld(d: InteriorDeps): boolean {
  const { picked: g, made } = d.held;
  if (!g) return false;
  const t = TEXT.interior.hands;
  const room = roomOfGrab(g);
  const link = linkOf(g);
  const record = recordFor(d, g.room);
  if (link !== null) {
    const l = linkRecord(d, link);
    const rooms = l?.ends.flatMap((e) => ('room' in e ? [e.room] : [])) ?? [];
    void inTurn(d, async () => (await commitJoint(d, TEXT.interior.links.label.remove, rooms, [l?.planned ? api.unmarkEntrance(link) : api.removeRoomLink(link)])) !== null);
    return true;
  }
  // The floor is all that there is of a platform.
  if (record?.extra?.platform !== undefined && (g.held === 'floor' || made?.what === 'platform')) {
    void inTurn(d, () => commitRooms(d, t.label.takeBack.platform, [room], [api.removeRoom(g.room)]));
    return true;
  }
  const shape = made?.what === 'bay' && made.added && record ? without(record, made.added) : null;
  if (shape) {
    void inTurn(d, () => commitRooms(d, t.label.takeBack.bay, [room], [api.reshapeRoom(g.room, shape)]));
    return true;
  }
  if (made?.what === 'raised') {
    // Without its piece there would be solid wall up to the ceiling where it stood: its floor goes down to the one beside it, and the doors on it with it.
    const to: api.PullTo = { by: plus([0, 0, 0], g.up, -DOWN_FT), ...(bothSides() ? { twin: true } : {}) };
    const { design, companion } = d.host();
    const means = api.pullMeans(design, companion, g, to);
    if (means.what === 'raised' && means.why === null) {
      void inTurn(d, () => commitRooms(d, t.label.takeBack.raised, [room], [api.pullRoom(g, to)]));
      return true;
    }
  }
  d.ctx.status(t.onlyPart, 'warning');
  return true;
}
