// SPDX-License-Identifier: MIT
// Which textures' sheets are out of date with their layers (Surface C Task 18B): what Commit now and the Source or Game
// default read. Core answers by a hash of every layer tile, and the first answer for tiles the page hasn't seen would hash
// them all at once (about 0.13 s for a 2048 px layer), so the hashes are made ready a few tiles at a time, in slices of a
// few milliseconds (api.warmCommitCheck), and the answer is asked for only when none is left. A stack drawn by where the
// faces' texels lie (a mask of faces or by shape, a gradient) can't be worked out in slices here: core answers for those in the document
// worker (`ask`), and what it said last stands until then. Layers that can't be read have nothing to commit.
import * as api from '@drydock-soh/core/api';
import { readsFaces, stackedTextures } from './stacks';
import { orNull } from '../../core-log';

export interface CommitWatchDeps {
  state(): { readonly design: api.Design; readonly companion: api.Companion };
  /** Which of the textures named are due, as core says in the document worker; null when the design moved on or the worker is gone. `current` says whether the answer is still waited for. Left out, core answers here. */
  ask?(textures: readonly string[], current: () => boolean): Promise<readonly string[] | null>;
  /** Runs `run` soon, after the page has had its turn (setTimeout 0 by default). */
  schedule?(run: () => void): void;
  now?(): number;
  /** Milliseconds one slice may take (8 by default). */
  sliceMs?: number;
  /** Tiles hashed between two looks at the clock (8 by default, about 1 ms). */
  batch?: number;
}

export class CommitWatch {
  private dueNow: ReadonlySet<string> = new Set();
  private working = false;
  private run = 0;
  private disposed = false;
  private readonly fns = new Set<() => void>();

  constructor(private readonly d: CommitWatchDeps) {}

  /** The ids of the textures whose sheet is out of date with their layers, as last worked out. */
  get due(): ReadonlySet<string> {
    return this.dueNow;
  }

  /** Whether the answer is being worked out for the state now (the one shown is the one before it). */
  get checking(): boolean {
    return this.working;
  }

  /** Calls `fn` when the answer changes or its working out ends. */
  onChange(fn: () => void): () => void {
    this.fns.add(fn);
    return () => void this.fns.delete(fn);
  }

  /** The design moved on: works out the answer again, at once when the hashes are ready, else over the next slices. */
  update(): void {
    if (this.disposed) return;
    const mine = ++this.run;
    this.working = true;
    this.step(mine);
  }

  private step(mine: number): void {
    if (this.disposed || mine !== this.run) return;
    const { design, companion } = this.d.state();
    const now = this.d.now ?? (() => performance.now());
    const until = now() + (this.d.sliceMs ?? 8);
    let ready = true;
    do {
      ready = api.warmCommitCheck(companion, this.d.batch ?? 8);
    } while (!ready && now() < until);
    if (!ready) {
      (this.d.schedule ?? ((run) => void setTimeout(run, 0)))(() => this.step(mine));
      return;
    }
    const due = new Set<string>(), far: string[] = [];
    for (const { texture, stack } of stackedTextures(companion)) {
      if (!texture.place) continue;
      if (this.d.ask && readsFaces(stack)) far.push(texture.id);
      else if (api.commitDue(design, companion, texture.id)) due.add(texture.id);
    }
    if (!far.length) return this.answer(due, false);
    this.answer(new Set([...due, ...far.filter((id) => this.dueNow.has(id))]), true);
    const current = (): boolean => !this.disposed && mine === this.run;
    void this.d.ask!(far, current).catch(orNull('which sheets are out of date')).then((said) => {
      if (!current()) return;
      this.answer(said ? new Set([...due, ...said]) : this.dueNow, false);
    });
  }

  private answer(due: ReadonlySet<string>, more: boolean): void {
    this.working = more;
    const same = due.size === this.dueNow.size && [...due].every((id) => this.dueNow.has(id));
    this.dueNow = same ? this.dueNow : due;
    for (const fn of [...this.fns]) fn();
  }

  dispose(): void {
    this.disposed = true;
    this.fns.clear();
  }
}
