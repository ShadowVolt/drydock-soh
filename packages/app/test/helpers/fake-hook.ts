// SPDX-License-Identifier: MIT
// A fake library hook over a temporary hook folder, answering per a script, and a clock the tests move by hand (Systems
// S1 Task 7). It does what the real hook does with the files (drydock-library-hook packages/library-hook/src/plugin.cpp
// poll and claimAndRun, request.cpp writeJsonAtomically): each requests/<id>.json is claimed by a rename to <id>.taken,
// and its result written to results/<id>.json through a .tmp and a rename. It is the only hook any test talks to.
import { existsSync, mkdirSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import type { HookOp } from '../../src/shared/library';

/** What the script answers a request with: the result's fields, 'leave' (the client isn't running: the file stays), or 'take' (claimed, no answer yet). */
export type Answer = Record<string, unknown> | 'leave' | 'take';

export class FakeHook {
  /** Every request it claimed, in order. */
  readonly seen: { id: string; op: string; req: Record<string, unknown> }[] = [];

  constructor(
    readonly dir: string,
    public script: Partial<Record<HookOp, (req: Record<string, unknown>, id: string) => Answer>>,
  ) {
    mkdirSync(join(dir, 'requests'), { recursive: true });
    mkdirSync(join(dir, 'results'), { recursive: true });
  }

  /** The request files waiting in requests/ (their names). */
  waiting(): string[] {
    return readdirSync(join(this.dir, 'requests')).filter((n) => n.endsWith('.json')).sort();
  }

  /** Handles every requests/*.json once; returns the ids it claimed. */
  step(): string[] {
    const ids: string[] = [];
    for (const name of this.waiting()) {
      const id = name.slice(0, -'.json'.length);
      const from = join(this.dir, 'requests', name);
      const req = JSON.parse(readFileSync(from, 'utf8')) as Record<string, unknown>;
      const op = String(req.op);
      const answer = this.script[op as HookOp]?.(req, id) ?? 'leave';
      if (answer === 'leave') continue;
      renameSync(from, join(this.dir, 'requests', `${id}.taken`));
      this.seen.push({ id, op, req });
      ids.push(id);
      if (answer !== 'take') this.answer(id, { op, ...answer });
    }
    return ids;
  }

  /** Writes a result for a claimed request, as the hook does: { id, ok: true, ...body }, through .tmp and a rename. */
  answer(id: string, body: Record<string, unknown>): void {
    this.raw(id, JSON.stringify({ id, ok: true, ...body }));
  }

  /** Writes any text as request `id`'s result file (a broken or a huge one). */
  raw(id: string, text: string | Uint8Array): void {
    const path = join(this.dir, 'results', `${id}.json`);
    writeFileSync(`${path}.tmp`, text);
    rmSync(path, { force: true });
    renameSync(`${path}.tmp`, path);
  }

  /** Writes files into results/ (a list's thumbnails, the thumbnail used). */
  files(names: Record<string, Uint8Array | string>): void {
    for (const [n, b] of Object.entries(names)) writeFileSync(join(this.dir, 'results', n), b);
  }

  /** The names in results/, sorted. */
  results(): string[] {
    const d = join(this.dir, 'results');
    return existsSync(d) ? readdirSync(d).sort() : [];
  }
}

/**
 * A clock for `every` timers: nothing runs until the test moves it. `tick(ms)` runs each timer as often as its period
 * fits, in time order, and lets the promises their work starts settle after each.
 */
export class FakeClock {
  now = 0;
  private timers = new Set<{ ms: number; next: number; fn: () => void }>();

  readonly every = (ms: number, fn: () => void): (() => void) => {
    const t = { ms, next: this.now + ms, fn };
    this.timers.add(t);
    return () => void this.timers.delete(t);
  };

  /** How many timers run now. */
  get running(): number {
    return this.timers.size;
  }

  async tick(ms: number): Promise<void> {
    const end = this.now + ms;
    for (;;) {
      let due: { ms: number; next: number; fn: () => void } | null = null;
      for (const t of this.timers) if (t.next <= end && (!due || t.next < due.next)) due = t;
      if (!due) break;
      this.now = due.next;
      due.next += due.ms;
      due.fn();
      await flush();
    }
    this.now = end;
    await flush();
  }
}

/** Lets queued promise callbacks run, and the ones they queue, a few rounds deep. */
export async function flush(): Promise<void> {
  for (let i = 0; i < 5; i++) await new Promise<void>((r) => setImmediate(r));
}
