// SPDX-License-Identifier: MIT
// A room as if Drydock kept track of it. Core answers a room's questions from its record, and a room found in the ship has
// none: it is taken over on a trial first (adoptRoom), asked, and let go of, so its panel shows the figures it will have.
import * as api from '@drydock-soh/core/api';
import type { RustDocument } from '@drydock-soh/core-rs';
import { trialEdits } from '../trial-edits';
import type { InteriorOn } from './index';

/** The key of the room `room` names, or null while Drydock doesn't keep track of it. */
export function keyOf(on: Pick<InteriorOn, 'companion'>, room: api.RoomRef): string | null {
  const rooms = on.companion.rooms?.rooms ?? {};
  if (typeof room === 'string') return Object.hasOwn(rooms, room) ? room : null;
  const all = Object.entries(rooms);
  const owns = all.find(([, r]) => r.parts.some((p) => p.part === room));
  return (owns ?? all.find(([, r]) => spaceParts(r).includes(room)))?.[0] ?? null;
}

/** The parts a room's shape is made of: a model's, never the hull's. */
export function spaceParts(r: api.RoomRecord): readonly number[] {
  const of = (s: api.Space): readonly number[] => (s.kind === 'parts' ? s.ids : s.kind === 'fit' ? s.of : []);
  return [...of(r.seen), ...(r.walked === null || r.walked === 'seen' ? [] : of(r.walked))];
}

/** What `use` makes of the room, by its key; `found`: it isn't kept track of, and what `use` is given is gone when it returns. */
export function withKept<T>(on: InteriorOn, room: api.RoomRef, use: (on: Pick<InteriorOn, 'design' | 'companion'>, key: string, found: boolean) => T): T {
  const key = keyOf(on, room);
  // Without the rest of `on`, which can't cross to the core in a question.
  const as = { design: on.design, companion: on.companion };
  if (key !== null) return use(as, key, false);
  const row = typeof room === 'number' ? api.roomList(on.design, on.companion).find((r) => r.key === null && r.parts.includes(room)) : undefined;
  if (!row) return use(as, room as string, false); // core refuses it in its own words, which for a part say what to do with it
  const before = new Set(Object.keys(on.companion.rooms?.rooms ?? {}));
  return trialEdits(on as unknown as RustDocument, [api.adoptRoom(row.parts)], (t) => {
    const now = Object.keys(t.companion.rooms?.rooms ?? {}).find((k) => !before.has(k));
    return use(t, now ?? String(room), true);
  });
}
