// SPDX-License-Identifier: MIT
// What of a room is pointed at, picked and held. Marks, the line at the pointer, the card and the menu read it here and nowhere else; the hands alone
// change `over` and `means` (hands.ts). The rooms picked stay the state's (InteriorState.rooms): a picked thing is always of the active one, and
// picking one picks its room. View state: nothing here is saved or undone.
import type * as api from '@drydock-soh/core/api';
import type { RoomId } from '../../../shared/interior-protocol';
import type { WallMarks } from './wall-line';

/** The room of a thing, as the page names it: one that Drydock doesn't keep yet comes as the lowest id of its parts, as in roomIdOf. */
export const roomOfGrab = (g: Pick<api.Grab, 'room'>): RoomId => (typeof g.room === 'number' ? `read:${g.room}` : g.room);

/** The same thing of the same room, wherever on it the pointer is. The two posts of a hallway's end have one name, and are told apart by their way out. */
export const sameThing = (a: api.Grab | null, b: api.Grab | null): boolean =>
  a === b || (a !== null && b !== null && a.held === b.held && a.room === b.room && a.of === b.of && a.space === b.space && a.whole === b.whole && a.out.every((x, i) => Math.abs(x - b.out[i]!) < 1e-6) && a.stretch[0] === b.stretch[0] && a.stretch[1] === b.stretch[1]);

/** The joint whose rim or sill a thing is, by its key; null for any other. */
export const linkOf = (g: Pick<api.Grab, 'of'>): string | null => /^(link-.+)\.[a-z]+$/.exec(g.of)?.[1] ?? null;

/** Pieces of a room's two spaces, by name. */
export interface Added {
  readonly seen: readonly string[];
  readonly walked: readonly string[];
}
/** What the last pull was taken for, what one click could make of it instead, and the pieces that it added to the room that was held. */
export type Made = Pick<api.PullMeans, 'what' | 'others'> & { readonly added?: Added };

export class HeldThing {
  private overNow: api.Grab | null = null;
  private marksNow: WallMarks | null = null;
  private roomNow: RoomId | null = null;
  private pickedNow: api.Grab | null = null;
  private meansNow: api.PullMeans | null = null;
  private holdingNow = false;
  private madeNow: Made | null = null;
  private carriedNow: api.Mat4 | null = null;
  private readonly listeners = new Set<() => void>();

  /** What the pointer is on in the view, and a press would take. */
  get over(): api.Grab | null {
    return this.overNow;
  }
  /** Where on the wall that is pointed at a pull can begin in line with something. */
  get wallMarks(): WallMarks | null {
    return this.overNow && this.marksNow;
  }
  /** A room pointed at as a whole: by its row in the list, or in the view where its parts are too small to be offered. */
  get overRoom(): RoomId | null {
    return this.roomNow;
  }
  get picked(): api.Grab | null {
    return this.pickedNow;
  }
  /** While something is held: what it will be; null until the core has said so. */
  get means(): api.PullMeans | null {
    return this.meansNow;
  }
  /** After a pull, for as long as what it made is picked and no other step came. */
  get made(): Made | null {
    return this.madeNow;
  }
  /** Where a move, a turn or a resize has the picked rooms now, from where they stand; null while none runs. */
  get carried(): api.Mat4 | null {
    return this.carriedNow;
  }
  /** Whether a pull runs. */
  get holding(): boolean {
    return this.holdingNow;
  }

  /** Calls `fn` after each change; answers what stops it. */
  onChange(fn: () => void): () => void {
    this.listeners.add(fn);
    return () => void this.listeners.delete(fn);
  }

  point(g: api.Grab | null, marks: WallMarks | null = null): void {
    // A stretch of a wall goes along with the pointer. The wall of a model or of a hull counts it from the pointer, so there only the lines tell where it is.
    const was = this.overNow;
    const off = (a: readonly number[], b: readonly number[] | undefined): boolean => a.some((x, i) => Math.abs(x - (b?.[i] ?? Infinity)) > 1e-3);
    const moved = g !== null && was !== null && g.held === 'wall' && (off(g.stretch, was.stretch) || g.lines.some((l, i) => l.length > 0 && off(l[0]!, was.lines[i]?.[0])));
    if (this.roomNow === null && sameThing(g, this.overNow) && !moved && (marks?.caught?.on ?? null) === (this.marksNow?.caught?.on ?? null)) return;
    this.marksNow = marks;
    this.roomNow = null;
    this.overNow = g;
    this.tell();
  }
  pointRoom(id: RoomId | null): void {
    if (id === this.roomNow && this.overNow === null) return;
    this.roomNow = id;
    this.overNow = null;
    this.tell();
  }
  /** Picks a thing, or lets go of it. Whoever calls it picks the room as well (InteriorState.pickRooms), first. */
  pick(g: api.Grab | null, made: Made | null = null): void {
    if (g === this.pickedNow && made === this.madeNow) return;
    this.pickedNow = g;
    this.madeNow = made;
    this.tell();
  }
  /** A pull runs and will be this; `on` false ends it. */
  hold(on: boolean, means: api.PullMeans | null = null): void {
    if (on === this.holdingNow && means === this.meansNow) return;
    this.holdingNow = on;
    this.meansNow = on ? means : null;
    this.tell();
  }
  carry(m: api.Mat4 | null): void {
    if (m === this.carriedNow) return;
    this.carriedNow = m;
    this.tell();
  }
  /** Lets go of everything: another design, or the tab is left. */
  clear(): void {
    this.overNow = this.pickedNow = this.meansNow = this.roomNow = this.madeNow = this.carriedNow = null;
    this.holdingNow = false;
    this.tell();
  }

  private tell(): void {
    for (const fn of [...this.listeners]) fn();
  }
}
