// SPDX-License-Identifier: MIT
// Rooms under the view's own G, R and S and its handles, with all three rings, X, Y and Z, typed numbers and snapping, as parts have them. The view asks for what isn't
// a part in one place (view/session-subject.ts); here is Interior's answer. What comes of it is one moveRooms or scaleRoom, and for Shift+D and Alt+D one duplicateRooms.
//
// A turn catches by itself where the active room stands upright, on its side or upside down, and at every 15 degrees; and rooms that hang upside down over another
// stand on its ceiling with theirs, turned there or moved there. Ctrl sets both free. The line at the pointer says what was caught.
//
// The outlines go with the pointer at once, and the rooms themselves come after them from the worker, with what hangs on them, as in every drag of the tab (EditDrag).
import * as api from '@drydock-soh/core/api';
import { isFound, roomRefOf, type RoomId } from '../../../shared/interior-protocol';
import { TEXT } from '../../../shared/text';
import type { SessionSubject, SubjectAsk, SubjectSource } from '../../view/session-subject';
import { reportRefusal } from '../../workspaces';
import type { InteriorDeps } from '../deps';
import { EditDrag } from '../drag';
import { column, minus, placed, shifted, size, times } from '../draw';
import { staysWithHull } from '../room-edits';
import { SNAP_PX, Snapper } from '../snaps';
import { roomToEdit } from './edit-room';
import { PointerLine } from './line';
import { ceilingUnder, placeOf, recordOf, refsOf, turned, type RoomsPlace } from './rooms-place';
import { roomTurnAt } from './ways';

/** Whether a room stays where its hull part is, and is moved with that in Model. */
export const hullHas = (d: InteriorDeps, id: RoomId): boolean => {
  const r = recordOf(d, id);
  return r !== undefined && staysWithHull(r);
};

/** Nearer than this to nothing at all it is no move. */
const still = (m: api.Mat4): boolean => m.every((x, i) => Math.abs(x - (i % 5 === 0 ? 1 : 0)) < (i % 4 === 3 ? 1e-4 : 1e-7));

/** By how much a matrix turns, from 0 to 180 degrees. */
const turnOf = (m: api.Mat4): number => (Math.acos(Math.max(-1, Math.min(1, (m[0]! + m[5]! + m[10]! - 1) / 2))) * 180) / Math.PI;

/**
 * The edits that resize rooms by `m`: each by how much its own three ways grew, and moved to where `m` has its middle. `frames`: of the rooms that Drydock doesn't
 * keep yet, the frame that taking them over gives each. Null while one isn't known.
 */
function scaled(d: InteriorDeps, rooms: readonly RoomId[], m: api.Mat4, frames: ReadonlyMap<RoomId, api.Mat4>): readonly api.Edit[] | null {
  const all = rooms.map((id) => recordOf(d, id)?.frame ?? frames.get(id));
  if (all.includes(undefined)) return null;
  return rooms.flatMap((id, i) => {
    const frame = all[i]!;
    const by = ([0, 1, 2] as const).map((k) => size(turned(m, column(frame, k)))) as unknown as api.Vec3;
    const at = column(frame, 3);
    const went = minus(placed(m, at), at);
    return [...(by.every((x) => Math.abs(x - 1) < 1e-7) ? [] : [api.scaleRoom(roomRefOf(id), by)]), ...(size(went) < 1e-4 ? [] : [api.moveRooms([roomRefOf(id)], shifted(went))])];
  });
}

/** What a session on these rooms works on: about the middle of the active room's floor, in that room's own axes. What hangs on them is drawn along. */
export function roomsSession(d: InteriorDeps, rooms: readonly RoomId[], tool: 'move' | 'rotate' | 'scale', copies: SubjectAsk['copies'] = 'none'): SessionSubject | { readonly refused: string } {
  const t = TEXT.interior.hands;
  const place = placeOf(d, rooms);
  if (!place) return { refused: TEXT.interior.needs.room };
  // The hull's inside is where the hull is. A copy of it would be too.
  if (rooms.some((r) => hullHas(d, r))) return { refused: t.hullTurns };
  const n = rooms.length;
  const label = copies === 'linked' ? t.label.linked(n) : copies === 'own' ? t.label.duplicate(n) : t.label[tool === 'move' ? 'move' : tool === 'rotate' ? 'turn' : 'scale'](n);
  // Only for whether it snaps: Ctrl turns that about, as everywhere.
  const snapper = tool === 'scale' ? null : new Snapper(d);
  const line = new PointerLine(d);
  /** The last turn asked for, and what it caught, in words. A typed one isn't asked for, so the words hold for a matrix that turns by as much. */
  let stood: { readonly deg: number; readonly caught: string | null } | null = null;
  /** Upside down over another room it stands on that one's ceiling. */
  const caught = (m: api.Mat4): { readonly to: api.Mat4; readonly said: readonly string[] } => {
    const near = tool === 'move' ? SNAP_PX * d.ctx.view.viewport.feetPerPixelAt(place.at) : undefined;
    const on = snapper?.on() && !still(m) ? ceilingUnder(d, rooms, m, near) : null;
    const said = stood?.caught && Math.abs(turnOf(m) - Math.abs(stood.deg - 360 * Math.round(stood.deg / 360))) < 0.01 ? [stood.caught] : [];
    return on ? { to: times(shifted(on.by), m), said: [...said, t.caught.ceiling(recordOf(d, on.room)?.name ?? TEXT.interior.aRoom)] } : { to: m, said };
  };
  let drag: EditDrag<api.Mat4> | null = null;
  // A room that Drydock doesn't keep has no frame here, and scaleRoom holds the middle of the one it gets: the worker tells it.
  const frames = new Map<RoomId, api.Mat4>();
  const host = d.host();
  let last: api.Mat4 | null = null;
  const known: Promise<unknown> | null = tool !== 'scale' || rooms.every((id) => recordOf(d, id)) ? null : Promise.all(rooms.filter((id) => !recordOf(d, id)).map(async (id) => {
    const a = await host.interior<'room'>({ kind: 'room', room: roomRefOf(id) });
    if (a.ok) frames.set(id, a.found.frame);
  })).then(() => void (last && drag?.live && drag.to(last)), (e) => reportRefusal(e, d.ctx.status));
  const edits = (m: api.Mat4): readonly api.Edit[] | null => {
    if (copies !== 'none') return [api.duplicateRooms(refsOf(rooms), m, copies === 'linked' ? { linked: true } : undefined)];
    if (still(m)) return null;
    if (tool !== 'scale') return [api.moveRooms(refsOf(rooms), m)];
    const list = scaled(d, rooms, m, frames);
    return list?.length ? list : null;
  };
  const begun = (): EditDrag<api.Mat4> => (drag ??= new EditDrag<api.Mat4>(d, { rooms, label: () => label, edits, want: { rooms: refsOf(rooms) } }));
  const over = (): void => {
    drag?.cancel();
    drag = null;
    line.dispose();
    snapper?.dispose();
    d.held.carry(null);
  };
  return {
    pivot: place.at,
    frame: place.frame,
    ...(tool === 'rotate' ? {
      turns: (deg: number, axis: api.Vec3, ctrl: boolean): number => {
        stood = roomTurnAt(deg, place.up, axis, snapper!.on({ ctrl }));
        return stood.deg;
      },
    } : {}),
    preview(m) {
      if (!m) return over();
      const { to, said } = caught(m);
      const px = d.ctx.view.pointer;
      if (px && said.length) line.show(said.join(', '));
      else line.hide();
      d.held.carry(to);
      begun().to((last = to));
    },
    async commit(m) {
      const run = begun();
      if (known) {
        await known;
        if (rooms.some((id) => !recordOf(d, id) && !frames.has(id))) {
          d.ctx.status(TEXT.interior.movedOn, 'warning');
          return false;
        }
      }
      const before = new Set(Object.keys(host.companion.rooms?.rooms ?? {}));
      run.to(caught(m).to);
      const made = await run.release();
      if (made && copies !== 'none' && d.host() === host) {
        // The copies are picked, as with parts, so the next G goes on with them.
        const now = Object.keys(host.companion.rooms?.rooms ?? {}).filter((k) => !before.has(k));
        // Those that were only found are kept from now on; they are no copies.
        const own = new Set(rooms.filter(isFound).map((id) => Number(id.slice(5))));
        const fresh = now.filter((k) => !recordOf(d, k)?.parts.some((p) => p.part !== null && own.has(p.part)));
        if (fresh.length) d.state.pickRooms(fresh);
      }
      return made;
    },
  };
}

/** Interior's subject, while its tab shows (session.ts). */
export function roomsSubject(d: InteriorDeps): SubjectSource {
  /** Where the rooms stand, for the state of the design and the pick it was worked out of: it is asked at every draw. */
  let kept: { readonly of: readonly unknown[]; readonly place: RoomsPlace | null } | null = null;
  const placeNow = (): RoomsPlace | null => {
    const { rooms, view } = d.state;
    const of = [d.host().companion, d.host().design, rooms, view];
    if (!kept || !of.every((x, i) => x === kept!.of[i])) kept = { of, place: rooms.length ? placeOf(d, rooms) : null };
    return kept.place;
  };
  return {
    spot: (tool) => {
      const { state, held } = d;
      if (!state.rooms.length || state.tool !== null || held.holding || state.rooms.some((r) => !state.atFloor(r) || hullHas(d, r))) return null;
      // Round the picked end of a hallway stands the ring that twists it.
      if (tool === 'rotate' && held.picked?.held === 'end') return null;
      const p = placeNow();
      return p && { pivot: p.at, frame: p.frame };
    },
    begin: ({ tool, copies }) => (d.state.rooms.length ? roomsSession(d, [...d.state.rooms], tool, copies) : null),
    shape: () => roomToEdit(d),
  };
}
