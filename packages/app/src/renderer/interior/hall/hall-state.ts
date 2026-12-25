// SPDX-License-Identifier: MIT
// What the form pane shows of a hallway: the picked one, laid straight, with the section and the corner in hand. It is FormState with a room in a part's place.
import type * as api from '@drydock-soh/core/api';
import type { RoomId } from '../../../shared/interior-protocol';
import { runLength } from '../../../shared/run-length';
import { TEXT } from '../../../shared/text';
import { FormState, type FormRow } from '../../model/form/form-state';
import type { WorkspaceContext } from '../../workspaces';
import { pickedRun, type PickedRun } from '../corridor-tool';
import type { InteriorDeps } from '../deps';
import { formOfRun } from './hall-shape';

export class HallState extends FormState {
  override readonly endNames = TEXT.interior.hallShape.ends as unknown as readonly [string, string];
  /** The tab's own state, while the tab is there. */
  private d: InteriorDeps | null = null;
  /** A number for each room that was shown, as FormState tells one thing from another by a number. */
  private readonly numbers = new Map<RoomId, number>();
  private last: { readonly run: api.Run; readonly shape: api.FormShape; readonly long: number } | null = null;

  constructor(ctx: WorkspaceContext) {
    super(ctx);
    // Any section's change is all of the hallway's until the user says otherwise.
    this.reach = 'all';
  }

  /** The tab came, with what is picked on it, or went. */
  here(d: InteriorDeps | null): void {
    this.d = d;
    this.picked();
  }
  /** Another room is picked. */
  look(): void {
    this.picked();
  }

  get hallway(): PickedRun | null {
    return this.d && pickedRun(this.d);
  }
  /** The hallway as a form, and how long it is. */
  get laid(): { readonly run: api.Run; readonly shape: api.FormShape; readonly long: number } | null {
    const run = this.hallway?.run;
    if (!run) return null;
    if (this.last?.run !== run) {
      const long = runLength(run);
      this.last = { run, long, shape: formOfRun(run, long) };
    }
    return this.last;
  }

  protected override pickedForm(): number | null {
    // Asked by FormState's own constructor too, before there is anything here.
    const room = this.numbers && this.hallway?.room;
    if (!room) return null;
    if (!this.numbers.has(room)) this.numbers.set(room, this.numbers.size + 1);
    return this.numbers.get(room)!;
  }
  override get name(): string {
    const h = this.hallway;
    return h ? (this.host.companion.rooms?.rooms[h.room]?.name ?? '') : '';
  }
  override get stored(): api.FormShape | null {
    return this.partNow === null ? null : (this.laid?.shape ?? null);
  }
  override get state(): 'drawn' | null {
    return this.partNow === null ? null : 'drawn';
  }
  override get forms(): readonly FormRow[] {
    return [];
  }
  override get copies(): readonly [] {
    return [];
  }
  override get strayed(): null {
    return null;
  }
  override get bothSides(): boolean {
    return false;
  }
  override get stands(): null {
    return null;
  }
}
