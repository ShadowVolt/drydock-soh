// SPDX-License-Identifier: MIT
// The designs and companions the page showed before, and still may be read by whoever kept one: a panel, an ask that waits.
// They are held weakly, so the engine lets each go once nobody has it (core-rs, the net in api/core.ts), and a late read
// simply works. The engine can't see what stands behind so small an object, so it may let go late: measured, the module
// holds some 200 MB at most over a hundred steps that each move every part of a large ship. Past LIMIT the oldest are let go
// here, whoever has them, and the log says so: a read of one refuses from then on.
import type { Companion, Design } from '@drydock-soh/core/api';
import { core, drop, isReady } from '@drydock-soh/core-rs';

/** Live bytes in the page's module past which old states are let go. The module itself stops at 3.5 GB. */
const LIMIT = 1.5 * 1024 ** 3;
/** The steps back that are never let go here. */
const STEPS = 16;
/** Between two looks where no step comes (a drag, which makes a design a move). */
const LOOK_MS = 1000;

export interface State {
  readonly design: Design;
  readonly companion: Companion;
}

export class PastStates {
  private step = 0;
  private list: { readonly step: number; readonly was: WeakRef<object> }[] = [];
  private looked = -Infinity;
  private over = false;
  private readonly kept = new Set<object>();

  constructor(private readonly o: { live(): number; limit: number; now(): number }) {}

  /** `now` is shown in place of `was`. */
  shown(now: State, was: State): void {
    this.step++;
    const past = [was.design, was.companion].filter((x) => x !== now.design && x !== now.companion);
    this.list = this.list.filter(({ was: w }) => {
      const x = w.deref();
      return x !== undefined && x !== now.design && x !== now.companion && !past.includes(x as never);
    });
    for (const x of past) this.list.push({ step: this.step, was: new WeakRef(x) });
    this.check();
  }

  /** `x` stays readable until the returned function is called, however many steps come: the ship Preview runs is drawn from the design it was entered with. */
  keep(x: object): () => void {
    this.kept.add(x);
    return () => void this.kept.delete(x);
  }

  /** The same look where no step comes: often called, seldom done. */
  look(): void {
    if (this.o.now() - this.looked >= LOOK_MS) this.check();
  }

  private check(): void {
    this.looked = this.o.now();
    const live = this.o.live();
    if (live <= this.o.limit) return void (this.over = false);
    const stays = (x: { step: number; was: WeakRef<object> }): boolean => x.step > this.step - STEPS || this.kept.has(x.was.deref() ?? this);
    const old = this.list.filter((x) => !stays(x)).flatMap((x) => x.was.deref() ?? []);
    this.list = this.list.filter(stays);
    for (const x of old) drop(x);
    // Said each time something goes, and once where nothing is left to go.
    if (old.length || !this.over) console.warn(`the view's core holds ${Math.round(live / 1024 ** 2)} MB: ${old.length} designs and companions shown more than ${STEPS} steps ago were let go`);
    this.over = true;
  }

  /** The core started again: what the one before held is gone. */
  clear(): void {
    this.list = [];
  }
}

/** The page's own. */
export const pastStates = new PastStates({ live: () => (isReady() ? core().liveBytes() : 0), limit: LIMIT, now: () => performance.now() });
