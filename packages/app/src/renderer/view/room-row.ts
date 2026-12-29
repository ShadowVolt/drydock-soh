// SPDX-License-Identifier: MIT
// Reusable Room assignment dropdown row used by both Model ItemPanel and Interior ThingCard.
// Eligible parts: Mesh (including Inner Walls), Window, Door, stations, consoles, turrets, furniture, decals.
// Refuses Hull, RoomVoid, and Light (Room) markers so detaching cannot spawn stray found rooms.
import type * as api from '@drydock-soh/core/api';
import type { RoomId, RoomListRow } from '../../shared/interior-protocol';
import { TEXT } from '../../shared/text';
import { isEligibleForRoom } from '../outliner/tree';
import { splitRoomAndModTags } from '../mods/tag-codec';
import { rowOf } from './part-rows';

const MIXED_VALUE = '__mixed__';

export interface RoomRowOptions {
  readonly host: () => { readonly design: api.Design; readonly companion: api.Companion };
  readonly rooms: () => readonly RoomListRow[];
  readonly onAssign: (ids: readonly number[], roomId: RoomId | null) => void;
}

function groupOfPart(design: api.Design, id: number): string {
  return rowOf(design, id)?.group ?? '';
}

function roomIdForGroup(design: api.Design, companion: api.Companion, rooms: readonly RoomListRow[], group: string): RoomId | null {
  if (!group) return null;
  const { room } = splitRoomAndModTags(group);
  if (!room) return null;
  const recs = companion.rooms?.rooms ?? {};
  // Tracked rooms match only their actual .SoH game group (never display name alone).
  for (const r of rooms) {
    if (r.key !== null) {
      if (r.gameGroup !== undefined && splitRoomAndModTags(r.gameGroup).room === room) return r.id;
      const rec = recs[r.key];
      if (rec?.light.some((l) => splitRoomAndModTags(l.group).room === room)) return r.id;
    }
  }
  for (const r of rooms) {
    if (r.key === null) {
      if (
        (r.gameGroup !== undefined && splitRoomAndModTags(r.gameGroup).room === room) ||
        r.parts.some((p) => splitRoomAndModTags(groupOfPart(design, p)).room === room) ||
        splitRoomAndModTags(r.name).room === room
      ) return r.id;
    }
  }
  return null;
}

export class RoomRow {
  readonly element: HTMLElement;
  private readonly select: HTMLSelectElement;
  private ids: readonly number[] = [];
  private valueNow = '';

  constructor(private readonly opts: RoomRowOptions) {
    const t = TEXT.interior.roomPart;
    this.element = document.createElement('div');
    this.element.className = 'prop part-room-row';
    this.element.hidden = true;
    const label = document.createElement('span');
    label.textContent = t.room;
    this.select = document.createElement('select');
    this.select.title = t.roomTip;
    this.select.addEventListener('change', () => this.choose(this.select.value));
    this.element.append(label, this.select);
  }

  get currentValue(): string {
    return this.valueNow;
  }

  /** Programmatically apply a dropdown choice (also invoked by the select change listener). */
  choose(val: string): void {
    if (val === MIXED_VALUE || !this.ids.length) return;
    this.valueNow = val;
    this.opts.onAssign(this.ids, val === '' ? null : val);
  }

  show(ids: readonly number[]): void {
    const { design, companion } = this.opts.host();
    const rooms = this.opts.rooms();
    const valid = ids.length > 0 && ids.every((id) => {
      const r = rowOf(design, id);
      return r !== null && isEligibleForRoom(r.typeName);
    });
    if (!valid) {
      this.ids = [];
      this.element.hidden = true;
      return;
    }
    this.ids = [...ids];
    this.element.hidden = false;

    const mapped = ids.map((id) => roomIdForGroup(design, companion, rooms, groupOfPart(design, id)) ?? '');
    const first = mapped[0]!;
    const mixed = mapped.some((v) => v !== first);
    this.valueNow = mixed ? MIXED_VALUE : first;

    const t = TEXT.interior.roomPart;
    const opts: HTMLOptionElement[] = [];
    if (mixed) {
      const m = document.createElement('option');
      m.value = MIXED_VALUE;
      m.textContent = t.mixed;
      m.disabled = true;
      opts.push(m);
    }
    const none = document.createElement('option');
    none.value = '';
    none.textContent = t.none;
    opts.push(none);
    for (const r of rooms) {
      const o = document.createElement('option');
      o.value = r.id;
      o.textContent = r.name;
      opts.push(o);
    }
    this.select.replaceChildren(...opts);
    this.select.value = this.valueNow;
  }
}
