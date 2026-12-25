// SPDX-License-Identifier: MIT
// Level View: while a room that lies tilted, on its side or upside down is picked, the camera takes the room's up for its own. The room looks as if it stood level then, and turning the
// view, framing and the views from the sides go by it (view/viewport.ts `level`). With no such room picked the ship's up is up again; the switch stays as it was set.
import type * as api from '@drydock-soh/core/api';
import { withUp } from '../../view/camera-math';
import { downOf } from '../../view/room-down';
import type { InteriorDeps, InteriorDrawing } from '../deps';
import { column } from '../draw';
import { recordOf } from '../hands/rooms-place';
import type { InteriorChange } from '../state';

/** The cosine of a degree: a room nearer to upright than that stands upright. */
const UPRIGHT = Math.cos(Math.PI / 180);
const views = new WeakMap<InteriorDeps, LevelView>();
/** The tab's one. */
export const levelView = (d: InteriorDeps): LevelView | null => views.get(d) ?? null;

export class LevelView implements InteriorDrawing {
  private onNow = false;

  constructor(private readonly d: InteriorDeps) {
    views.set(d, this);
  }
  get on(): boolean {
    return this.onNow;
  }
  /** The picked room's up; null for a room that stands upright in the ship, and with none or several picked. */
  get up(): api.Vec3 | null {
    const [room, more] = this.d.state.rooms;
    if (room === undefined || more !== undefined) return null;
    const r = recordOf(this.d, room);
    const row = this.d.state.row(room);
    const down = !r && row ? downOf(this.d.host().design, row.parts) : null;
    const up = r ? column(r.frame, 2) : down?.kind === 'leans' ? down.up : null;
    return up && up[2] < UPRIGHT ? up : null;
  }
  toggle(): void {
    this.onNow = !this.onNow;
    this.follow();
  }
  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('rooms') || what.has('view') || what.has('design')) this.follow();
  }
  dispose(): void {
    this.set(null);
  }

  private follow(): void {
    this.set(this.onNow ? this.up : null);
  }
  private set(up: api.Vec3 | null): void {
    const { view } = this.d.ctx;
    const { viewport } = view;
    const was = viewport.level;
    if (up === was || (up && was && up.every((x, i) => Math.abs(x - was[i]!) < 1e-9))) return;
    viewport.level = up;
    viewport.orbit = withUp(viewport.orbit, up ?? undefined);
    view.cameraMoved(false);
  }
}
