// SPDX-License-Identifier: MIT
// What a tool's next click would make, drawn before it: the very edits, run on a trial in the document worker as a drag's
// are (drag.ts), the newest only. Beside the picture come core's words about it, or why it can't be.
import * as api from '@drydock-soh/core/api';
import type { PreviewAnswer } from '../../shared/doc-protocol';
import type { RoomId } from '../../shared/interior-protocol';
import type { InteriorDeps } from './deps';
import { Newest } from './drag';
import { adoptions } from './room-edits';
import { sentence } from './wall-aim';

export interface PreviewSaid {
  readonly notes: readonly string[];
  /** Why it can't be made; null when it can. */
  readonly refused: string | null;
}

export class StepPreview {
  said: PreviewSaid | null = null;
  private on = false;
  private readonly asks: Newest<{ readonly rooms: readonly RoomId[]; readonly edits: readonly api.Edit[] }, PreviewAnswer>;

  constructor(private readonly d: InteriorDeps, private readonly told: () => void) {
    this.asks = new Newest(
      (q) => {
        const host = d.host();
        return host.preview(api.handEdits([...adoptions(d, q.rooms), ...q.edits], host.companion));
      },
      (a) => this.took(a),
      (e) => {
        if (!this.on) return;
        this.said = { notes: [], refused: sentence(e instanceof Error ? e.message : String(e)) };
        d.previews.show(d, null);
        this.told();
      },
    );
  }

  /** Shows what `edits`, which change `rooms`, would make; null: nothing. */
  want(rooms: readonly RoomId[], edits: readonly api.Edit[] | null): void {
    this.on = edits !== null;
    if (edits) return this.asks.want({ rooms, edits });
    this.asks.forget();
    if (this.said === null && this.d.previews.now === null) return;
    this.said = null;
    this.d.previews.show(this.d, null);
    this.told();
  }
  dispose(): void {
    this.on = false;
    this.asks.stop();
    this.d.previews.show(this.d, null);
  }

  private took(a: PreviewAnswer): void {
    if (!this.on || (!a.ok && 'stale' in a)) return;
    this.said = a.ok ? { notes: a.notes, refused: null } : { notes: [], refused: sentence(a.refused) };
    this.d.previews.show(this.d, a.ok ? a : null);
    this.told();
  }
}
