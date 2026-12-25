// SPDX-License-Identifier: MIT
// A question of the interior kept up to date: asked of the document worker for the design as it is shown, and again when
// the design or the question changes. One ask runs at a time; an answer to a question that has changed since is dropped.
// Panels never call DocumentHost.interior for something they keep on screen: they follow it.
import type { InteriorAsk, InteriorAsks, InteriorKind } from '../../shared/interior-protocol';
import type { DocumentHost } from '../document';

export interface FollowOptions<K extends InteriorKind> {
  host(): DocumentHost;
  /** The question now; null while there is none (no room is picked, say), and nothing is asked. */
  ask(): InteriorAsk<K> | null;
  got(found: InteriorAsks[K]['answer']): void;
  /** Core refused, in its words. Left out, it is logged. */
  failed?(why: string): void;
}

export class Follower<K extends InteriorKind> {
  private asking = false;
  private again = false;
  private stopped = false;

  constructor(private readonly o: FollowOptions<K>) {}

  /** The design or the question changed: asks, or asks again once the ask in flight is answered. */
  changed(): void {
    if (this.stopped) return;
    if (this.asking) this.again = true;
    else void this.run();
  }

  /** Asks no more, and drops an answer on its way. */
  stop(): void {
    this.stopped = true;
  }

  private async run(): Promise<void> {
    this.asking = true;
    try {
      do {
        this.again = false;
        const ask = this.o.ask();
        if (!ask) return;
        const host = this.o.host();
        const mark = host.mark;
        const a = await host.interior<K>(ask);
        if (this.stopped) return;
        if (host !== this.o.host()) this.again = true;
        if (this.again) continue;
        if (a.ok) this.o.got(a.found);
        else if ('refused' in a) (this.o.failed ?? ((why) => console.warn(`the interior's "${ask.kind}" was refused: ${why}`)))(a.refused);
        // Stale: a step is on its way, and whoever follows the design calls `changed` when it is here. When it came meanwhile, ask now.
        else if (host.mark !== mark) this.again = true;
      } while (this.again && !this.stopped);
    } finally {
      this.asking = false;
    }
  }
}
