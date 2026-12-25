// SPDX-License-Identifier: MIT
// What a click in the view puts something on: a wall, a floor or an object, with the room it is of or stands in and the up there is there. The tools that place a use, a whole
// working place or a thing ask it (things/attach-tool.ts, workplace-tool.ts, things/hang-tool.ts), and it shows what the click would make: the very edits, run on a
// trial, one at a time and always the newest.
import * as api from '@drydock-soh/core/api';
import type { PreviewAnswer } from '../../shared/doc-protocol';
import type { RoomId } from '../../shared/interior-protocol';
import { reportRefusal } from '../workspaces';
import type { InteriorDeps, Px } from './deps';
import { Newest } from './drag';
import { adoptions } from './room-edits';
import { floorBelow, landingAt, type Landing } from './things/at-pointer';

export interface Aimed {
  readonly room: RoomId;
  readonly point: api.Vec3;
  readonly normal: api.Vec3;
  /** The room's up at that place. */
  readonly up: api.Vec3;
  /** The way to the viewer. */
  readonly toward: api.Vec3;
  /** The object under it; null for a room's own wall, floor or ceiling, drawn or not. */
  readonly object: number | null;
  /** The floor under it, for a wall or a ceiling; null where there is none, and on a floor. */
  readonly floor?: { readonly at: api.Vec3; readonly up: api.Vec3 } | null;
}

export class RoomAim {
  private readonly previews: Newest<readonly api.Edit[], PreviewAnswer>;
  private asked = '';
  private hushed = false;
  private gone = false;

  /** `picked`: the room that is meant where a part is of several. */
  constructor(private readonly d: InteriorDeps, private readonly picked: () => RoomId | null = () => null) {
    this.previews = new Newest(
      (edits) => d.host().preview(api.handEdits(edits, d.host().companion), {}),
      (a) => {
        if (!this.hushed && this.asked !== '') d.previews.show(d, a.ok ? a : null);
      },
      (e) => reportRefusal(e, d.ctx.status),
    );
  }

  /** What lies under a place of the view, in whatever room or in none. `leave`: parts the pointer goes through, as those that are being put down. */
  landing(px: Px, leave: readonly number[] = []): Landing | null {
    return landingAt(this.d, px, leave, this.picked());
  }

  /** Null: nothing is there. `room` null: what is there is in no room. */
  at(px: Px): Aimed | { readonly room: null } | null {
    const l = this.landing(px);
    if (!l || l.room === null) return l && { room: null };
    const floor = l.on === 'wall' || l.on === 'ceiling' ? floorBelow(this.d, l) : null;
    return { room: l.room, point: l.at, normal: l.normal, up: l.up, toward: this.d.ctx.view.viewport.basis().toward, object: l.object, floor };
  }

  /** Shows what `edits` make in a room, or with null in none, in place of what was shown; null: nothing. `key`: what tells them from others, for edits that hold a whole library. */
  show(put: { readonly room: RoomId | null; readonly edits: readonly api.Edit[] } | null, key: string = put ? JSON.stringify(put.edits) : ''): void {
    if (!put) {
      this.previews.forget();
      this.asked = '';
      return this.d.previews.show(this.d, null);
    }
    if (key === this.asked) return;
    this.asked = key;
    this.previews.want([...(put.room === null ? [] : adoptions(this.d, [put.room])), ...put.edits]);
  }
  /** The next place is asked for though it is the same: the design took a step. */
  again(): void {
    this.asked = '';
  }
  /** Round a step: what is on its way isn't shown over it, and nothing is afterward. */
  async sending(step: () => Promise<boolean>): Promise<boolean> {
    this.hushed = true;
    this.previews.forget();
    try {
      return await step();
    } finally {
      this.hushed = false;
      this.asked = '';
      // Another tool may have the preview by now.
      if (!this.gone) this.d.previews.show(this.d, null);
    }
  }
  get busy(): boolean {
    return this.hushed;
  }
  dispose(): void {
    this.gone = true;
    this.previews.stop();
    this.d.previews.show(this.d, null);
  }
}
