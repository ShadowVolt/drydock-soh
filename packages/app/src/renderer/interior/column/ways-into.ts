// SPDX-License-Identifier: MIT
// What leads into a room, in words.
import type { LinkView, RoomId } from '../../../shared/interior-protocol';
import { TEXT } from '../../../shared/text';
import { listOf } from './room-set';

/** What leads into a room, a sentence for each kind: "Doors to Bridge and Corridor. Stairs to Hold." A joint that came apart or is only marked leads nowhere. */
export function waysInto(id: RoomId, links: readonly LinkView[]): string {
  const [t, l] = [TEXT.interior.room, TEXT.interior.links];
  const by = new Map<string, Set<string>>();
  for (const x of links) {
    if (x.kind === 'window' || x.gap !== null || x.planned || !x.rooms.includes(id)) continue;
    const kind = x.kind === 'opening' || x.kind === 'entrance' ? 'door' : x.kind;
    const to = by.get(kind) ?? new Set<string>();
    by.set(kind, to);
    x.rooms.forEach((r, i) => r !== id && to.add(x.names[i] ?? t.outside));
  }
  const doors = [...(by.get('door') ?? [])];
  const rest = [...by].filter(([kind, to]) => kind !== 'door' && to.size).map(([kind, to]) => l.to(l.kinds[kind as keyof typeof l.kinds], listOf([...to])));
  return [...(doors.length ? [t.doors(listOf(doors), doors.length)] : rest.length ? [] : [t.noDoor]), ...rest].map((x) => `${x}.`).join(' ');
}
