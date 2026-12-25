// SPDX-License-Identifier: MIT
// What the api's TypeScript files share and no caller sees.
import { HANDLE, type Handle } from '../wire';
import type { Companion, Edit } from './types/api';

/** `v` frozen all the way down, as the api's tables are; typed arrays, Maps and Sets can't be. */
export function freeze<T>(v: T): T {
  if (v === null || typeof v !== 'object' || ArrayBuffer.isView(v) || v instanceof Map || v instanceof Set) return v;
  for (const x of Object.values(v)) freeze(x);
  return Object.freeze(v);
}

/** An edit as data, without the trailing arguments left out (undefined, or null as JSON gives it). */
export function edit(op: string, ...args: unknown[]): Edit {
  while (args.length && (args[args.length - 1] === undefined || args[args.length - 1] === null)) args.pop();
  return { op, args } as Edit;
}

/**
 * Objects by the number the module has for each (a `Rev`), for as long as somebody holds them: what makes the same thing the
 * same object (SWITCH.md, "Identity").
 */
export class Known<T extends object> {
  private readonly held = new Map<number, WeakRef<T>>();
  /** How many entries there may be before those nobody holds are looked for. */
  private most = 256;

  get(rev: number): T | undefined {
    return this.held.get(rev)?.deref();
  }

  set(rev: number, v: T): T {
    if (this.held.size >= this.most) {
      for (const [k, w] of this.held) if (!w.deref()) this.held.delete(k);
      this.most = Math.max(256, 2 * this.held.size);
    }
    this.held.set(rev, new WeakRef(v));
    return v;
  }

  delete(rev: number): void {
    this.held.delete(rev);
  }

  /** Those that somebody may still hold. */
  *live(): Generator<T> {
    for (const w of this.held.values()) {
      const v = w.deref();
      if (v) yield v;
    }
  }

  clear(): void {
    this.held.clear();
  }
}

/** The handle of the module's own empty companion, once a module is loaded (core.ts). */
export const emptyHandle: { now: Handle | null } = { now: null };
/** `c`, which stands for that one: it crosses as its handle, and whole while no module is there. */
export function standsForEmpty(c: Companion): Companion {
  return Object.defineProperty(c, HANDLE, { get: () => emptyHandle.now ?? undefined });
}
