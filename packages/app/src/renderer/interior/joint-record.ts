// SPDX-License-Identifier: MIT
// The ship's joints as the page reads them: one list for every panel and drawing of this kind, asked once for each state of
// the design, and what the record remembers of a joint besides (a lift's stops, an entrance's way down), read from the companion.
import type * as api from '@drydock-soh/core/api';
import { roomRefOf, type LinkView, type RoomId } from '../../shared/interior-protocol';
import type { DocumentHost } from '../document';
import type { InteriorDeps } from './deps';
import { Follower } from './follow';
import { commitRooms } from './room-edits';
import type { InteriorChange } from './state';

/** The list, shared by whoever holds it: `hold` once, `update` with the tab's changes, `drop` at the end. */
export class Joints {
  private static readonly of = new WeakMap<InteriorDeps, Joints>();
  static hold(d: InteriorDeps, changed: () => void): { readonly joints: Joints; drop(): void } {
    let j = Joints.of.get(d);
    if (!j) Joints.of.set(d, (j = new Joints(d)));
    const mine = j;
    mine.listeners.add(changed);
    return {
      joints: mine,
      drop: () => {
        mine.listeners.delete(changed);
        if (mine.listeners.size) return;
        mine.follower.stop();
        Joints.of.delete(d);
      },
    };
  }

  /** Every link of the ship, null before the first answer. */
  all: readonly LinkView[] | null = null;
  private readonly listeners = new Set<() => void>();
  private readonly follower: Follower<'links'>;
  private due = false;

  private constructor(d: InteriorDeps) {
    this.follower = new Follower<'links'>({
      host: () => d.host(),
      ask: () => ({ kind: 'links', room: null }),
      got: (all) => {
        this.all = all;
        for (const fn of [...this.listeners]) fn();
      },
    });
    this.ask();
  }

  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('design')) this.ask();
  }
  /** Every link as whoever holds them has it; null for nobody, or before the first answer. */
  static now(d: InteriorDeps): readonly LinkView[] | null {
    return Joints.of.get(d)?.all ?? null;
  }
  one(key: string | null): LinkView | null {
    return key === null ? null : (this.all?.find((l) => l.key === key) ?? null);
  }

  /** Several holders hear of the same step: one ask answers them all. */
  private ask(): void {
    if (this.due) return;
    this.due = true;
    queueMicrotask(() => {
      this.due = false;
      this.follower.changed();
    });
  }
}

// ------------------------------------------------------------------ what the record remembers

export interface StopMade {
  readonly id: string;
  readonly name: string;
  /** The user typed the name; else it follows its room's. */
  readonly typed: boolean;
  /** The door there. */
  readonly door: number | null;
}
export interface JointMade {
  readonly stops: readonly StopMade[];
  /** A lift car's inside, width, depth and height; null for one whose car is a piece of a floor. */
  readonly size: api.Vec3 | null;
  readonly down: { readonly by: api.WayDown['by']; readonly width: number | null; readonly withGear: boolean; readonly hangar: { readonly vehicles: boolean } | null } | null;
}

const bag = (v: unknown): Readonly<Record<string, unknown>> => (v !== null && typeof v === 'object' ? (v as Record<string, unknown>) : {});
const list = (v: unknown): readonly unknown[] => (Array.isArray(v) ? v : []);
const number = (v: unknown): number | null => (typeof v === 'number' && Number.isFinite(v) ? v : null);

/** What core keeps of a joint under its `made` (rust/src/interior/keep.rs). What can't be read is as if it weren't there. */
export function madeOf(l: api.RoomLink | undefined): JointMade {
  const m = bag(l?.extra?.made);
  const held = list(m.held).map(bag);
  const size = list(m.size).map(number);
  const down = bag(m.down);
  const by = (['none', 'ladder', 'ramp', 'stairs'] as const).find((b) => b === down.by);
  return {
    stops: list(m.stops).map(bag).flatMap((s) => (typeof s.id === 'string' && typeof s.name === 'string' ? [{ id: s.id, name: s.name, typed: s.typed === true, door: number(held.find((h) => h.stop === s.id)?.part) }] : [])),
    size: size.length === 3 && size.every((x) => x !== null) ? (size as unknown as api.Vec3) : null,
    down: by ? { by, width: number(down.width), withGear: down.withGear === true, hangar: typeof down.hangar === 'boolean' ? { vehicles: down.hangar } : null } : null,
  };
}
export const linkRecord = (d: InteriorDeps, key: string): api.RoomLink | undefined => {
  const links = d.host().companion.rooms?.links;
  return links && Object.hasOwn(links, key) ? links[key] : undefined;
};

/** A lift's stops as setLiftLink takes them whole, those whose room is gone left out. */
export function stopsOf(l: LinkView, made: JointMade): (api.LiftLinkStop & { readonly room: api.RoomRef })[] {
  return l.rooms.flatMap((room, i) => (room === null || !made.stops[i] ? [] : [{ room: roomRefOf(room), at: l.at[i]!, name: made.stops[i].name }]));
}

// ------------------------------------------------------------------ making a step

export interface JointStep {
  /** What core said of it. */
  readonly notes: readonly string[];
  /** The link and the room it added, by key. */
  readonly added: string | null;
  readonly room: RoomId | null;
}
/** A step made through commitRooms. Null: not made, and the status bar said why. */
export async function commitJoint(d: InteriorDeps, label: string, rooms: readonly (RoomId | null)[], edits: readonly api.Edit[]): Promise<JointStep | null> {
  const host: DocumentHost = d.host();
  const { links, rooms: were } = { ...host.companion.rooms };
  const fresh = (now: object | undefined, was: object | undefined): string | null => Object.keys(now ?? {}).filter((k) => !Object.hasOwn(was ?? {}, k)).at(-1) ?? null;
  let notes: readonly string[] = [];
  const off = host.onChange((e, by) => {
    if (by === 'user') notes = e.notes ?? [];
  });
  try {
    if (!(await commitRooms(d, label, rooms.filter((r) => r !== null), edits))) return null;
  } finally {
    off();
  }
  return { notes, added: fresh(host.companion.rooms?.links, links), room: fresh(host.companion.rooms?.rooms, were) };
}
