// SPDX-License-Identifier: MIT
// The api's classes that stay TypeScript because they are a host's own: the check server, the check host (check-host.ts) and
// its client (check-client.ts), and the lookup of points. Their words are in types/host and types/build/hull/mirror.ts.
import { SohError } from '../errors';
import { allChecks, loadDesign, patchDesign } from './calls';
import { CoreLost, drop, op, restart } from './core';
import { CheckHost as RustHost } from './check-host';
import type { CheckAnswer, CheckHost as Host, CheckJob, CheckServerOptions, Design } from './types/api';
import type { Vec3 } from './types/format/binary';

export type CheckHost = Host;
export const CheckHost = RustHost as unknown as typeof Host;
export { CheckClient } from './check-client';

const NOTHING_LOADED = 'no design is loaded';
const message = (e: unknown): string => (e instanceof Error ? e.message : String(e)) || 'unknown error';

/**
 * Where a host's checks run when they are handed out: types/api.ts says what it does with each job. The copy is its own,
 * and it lets each one go when the next is made.
 *
 * When the core fails in a check (CoreLost), that check is answered with why, and so is every check until the design
 * changes. The change after it is answered with 'mirrorLost', so the host loads the design as it is by then, into a new
 * core. So a design that brings the core down costs one core for each change, and never a loop.
 */
export class CheckServer {
  /** The design as the loads and patches so far made it; null before the first load, and after one that failed. */
  private mirror: Design | null = null;
  /** Why the copy can't be checked until the next load (a patch didn't fit, or the load failed); null when it can. */
  private broken: string | null = null;
  /** How the core failed in a check of this copy; null when it didn't. */
  private crash: string | null = null;

  constructor(private readonly o: CheckServerOptions) {}

  /** The copy as it is now; null when there is none to check. */
  get design(): Design | null {
    return this.mirror;
  }

  /** Handles one job: a load or patch changes the copy, a check answers with one 'checked'. `patchBytes` is a patch as `mirror.diff` gives it, null where the design stayed. */
  handle(j: CheckJob | { readonly type: 'patchBytes'; readonly patch: Uint8Array | null }): void {
    if (j === null || typeof j !== 'object') return;
    switch (j.type) {
      case 'load':
        this.crash = null;
        try {
          this.become(loadDesign(j.bytes));
          this.broken = null;
        } catch (e) {
          this.broken = `the design could not be loaded for its check: ${this.failed(e)}`;
          this.become(null);
        }
        return;
      case 'patch':
      case 'patchBytes':
        if (this.broken !== null) return; // already lost: wait for the load
        if (this.mirror === null) {
          this.lose(this.crash === null ? 'a change came with no design loaded to apply it to' : `the core failed in the check before this change: ${this.crash}`);
          return;
        }
        try {
          this.become(j.type === 'patch' ? patchDesign(this.mirror, j.patch) : j.patch ? op('mirror.patch', { on: this.mirror, sent: { patch: j.patch, sections: [], pixels: [], images: {} } }).design : this.mirror);
        } catch (e) {
          this.lose(`a change didn't fit the design here: ${this.failed(e)}`);
        }
        return;
      case 'check': {
        const { id, version } = j;
        if (this.mirror === null) {
          this.o.post({ type: 'checked', id, version, ok: false, error: this.broken ?? this.crash ?? NOTHING_LOADED });
          return;
        }
        let answer: CheckAnswer;
        try {
          const t = this.o.now();
          const result = allChecks(this.mirror, { shapeNotes: j.shapeNotes === true, exactCompressed: j.exactCompressed !== false });
          answer = { type: 'checked', id, version, ok: true, result, ms: this.o.now() - t };
        } catch (e) {
          const error = this.failed(e);
          if (e instanceof CoreLost) this.crash = error;
          answer = { type: 'checked', id, version, ok: false, error };
        }
        this.o.post(answer);
        return;
      }
      default:
        return;
    }
  }

  /** `d` in the copy's place, which is let go. */
  private become(d: Design | null): void {
    const old = this.mirror;
    this.mirror = d;
    if (old !== null && old !== d) drop(old);
  }

  /** The words of what went wrong. After a failure of the core itself the next call starts another, and the copy went with this one. */
  private failed(e: unknown): string {
    if (e instanceof CoreLost) {
      this.mirror = null;
      restart();
    }
    return message(e);
  }

  /** The copy is out of step: say so once, and refuse checks until the next load. */
  private lose(error: string): void {
    this.become(null);
    this.broken = error;
    this.o.post({ type: 'mirrorLost', error });
  }
}

/** A cell's three indices hashed to one number: two cells that hash alike share a list, which the distance test sorts out. */
const hash = (x: number, y: number, z: number): number => Math.imul(x, 73856093) ^ Math.imul(y, 19349663) ^ Math.imul(z, 83492791);

/**
 * Values found by place: `near(p)` gives the value of the entry within `tolFt` of `p` on every axis, the nearest by
 * the largest of the three distances, ties to the first added; undefined when none is that close. With `first`, the
 * first added among those within `tolFt` wins, however near the others are (the weld's own rule: the lowest index).
 */
export class PointLookup<T> {
  private readonly cells = new Map<number, number[]>();
  private readonly at: Vec3[] = [];
  private readonly values: T[] = [];
  private readonly first: boolean;

  constructor(entries: readonly { readonly at: readonly number[]; readonly value: T }[], private readonly tolFt: number, o: { first?: boolean } = {}) {
    if (!(typeof tolFt === 'number' && Number.isFinite(tolFt) && tolFt > 0)) throw new SohError('PointLookup: tolFt must be feet above 0');
    if (!Array.isArray(entries)) throw new SohError('PointLookup: entries must be a list of { at, value }');
    this.first = o?.first === true;
    entries.forEach((e, i) => {
      const p = e?.at;
      if (!Array.isArray(p) || p.length !== 3 || !p.every((x) => typeof x === 'number' && Number.isFinite(x))) {
        throw new SohError(`PointLookup: entries[${i}].at must be a point [x, y, z] of finite numbers`);
      }
      const k = hash(this.cell(p[0]!), this.cell(p[1]!), this.cell(p[2]!));
      const list = this.cells.get(k);
      if (list) list.push(i);
      else this.cells.set(k, [i]);
      this.at.push([p[0]!, p[1]!, p[2]!]);
      this.values.push(e.value);
    });
  }

  private cell(x: number): number {
    return Math.floor(x / this.tolFt);
  }

  /** The value of the entry nearest `p` within the tolerance on every axis (see the class), or undefined. */
  near(p: readonly number[]): T | undefined {
    const tol = this.tolFt;
    const c = [this.cell(p[0]!), this.cell(p[1]!), this.cell(p[2]!)] as const;
    let best = -1;
    let bestD = Infinity;
    for (let dx = -1; dx <= 1; dx++) for (let dy = -1; dy <= 1; dy++) for (let dz = -1; dz <= 1; dz++) {
      for (const i of this.cells.get(hash(c[0] + dx, c[1] + dy, c[2] + dz)) ?? []) {
        const q = this.at[i]!;
        const d = Math.max(Math.abs(q[0] - p[0]!), Math.abs(q[1] - p[1]!), Math.abs(q[2] - p[2]!));
        if (d > tol) continue;
        // Cells that hash alike are looked at more than once, and in no set order: the rule picks the same entry anyway.
        if (this.first ? best < 0 || i < best : d < bestD || (d === bestD && i < best)) {
          best = i;
          bestD = d;
        }
      }
    }
    return best < 0 ? undefined : this.values[best];
  }
}
