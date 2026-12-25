// SPDX-License-Identifier: MIT
// The picked room as the worker gives it, asked once for each state of the design: the room's panel and the fit marks both
// show it, and on a large room the answer takes a while.
import { roomRefOf, type RoomView } from '../../shared/interior-protocol';
import type { DocumentHost } from '../document';
import type { InteriorDeps } from './deps';
import { Follower } from './follow';
import type { InteriorChange } from './state';

/** Shared by whoever holds it: `hold` once, `update` with the tab's changes, `drop` at the end. */
export class RoomLook {
  private static readonly of = new WeakMap<InteriorDeps, RoomLook>();
  static hold(d: InteriorDeps, changed: () => void): { readonly look: RoomLook; drop(): void } {
    let l = RoomLook.of.get(d);
    if (!l) RoomLook.of.set(d, (l = new RoomLook(d)));
    const mine = l;
    mine.listeners.add(changed);
    return {
      look: mine,
      drop: () => {
        mine.listeners.delete(changed);
        if (mine.listeners.size) return;
        mine.follower.stop();
        RoomLook.of.delete(d);
      },
    };
  }

  /** The active room as it was last answered; null before that, and when core refused it. */
  room: RoomView | null = null;
  /** Why there is none, in core's words. */
  why: string | null = null;
  /** The design's mark that `room` is of. */
  private mark: DocumentHost['mark'] | null = null;
  private due = false;
  private readonly listeners = new Set<() => void>();
  private readonly follower: Follower<'room'>;

  private constructor(private readonly d: InteriorDeps) {
    const got = (room: RoomView | null, why: string | null): void => {
      [this.room, this.why, this.mark] = [room, why, d.host().mark];
      for (const fn of [...this.listeners]) fn();
    };
    this.follower = new Follower<'room'>({
      host: () => d.host(),
      ask: () => (d.state.activeRoom === null ? null : { kind: 'room', room: roomRefOf(d.state.activeRoom) }),
      got: (v) => got(v, null),
      failed: (why) => got(null, why),
    });
  }

  /** `room` while it is of the design as it is now. */
  get fresh(): RoomView | null {
    return this.mark === this.d.host().mark ? this.room : null;
  }

  /** Several holders hear of the same change: one ask answers them all. */
  update(what: ReadonlySet<InteriorChange>): void {
    if (this.due || !(what.has('rooms') || what.has('design'))) return;
    this.due = true;
    queueMicrotask(() => {
      this.due = false;
      this.follower.changed();
    });
  }
}
