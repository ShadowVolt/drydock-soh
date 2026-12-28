// SPDX-License-Identifier: MIT
// Which parts a step made, changed and took away. A new part takes the lowest free number, so one that an edit freed may be a
// new part's by the end of the step; the core's event then calls that part changed.
import type { ChangeEvent, Edit } from '@drydock-soh/core/api';

/** What one edit of a step did to the parts. */
export interface Did {
  readonly made: readonly number[];
  readonly gone: readonly number[];
}

export interface PartIds {
  readonly added: readonly number[];
  readonly removed: readonly number[];
  readonly changed: readonly number[];
}

const NONE: readonly number[] = Object.freeze([]);

/** A change's part ids; none for a design change that doesn't give them (a host's own command), or a companion change. */
export const idsOf = (change: ChangeEvent): PartIds =>
  change.kind === 'companion'
    ? { added: NONE, removed: NONE, changed: NONE }
    : { added: change.added ?? NONE, removed: change.removed ?? NONE, changed: change.changed ?? NONE };

export const didOf = (change: ChangeEvent): Did => ({ made: idsOf(change).added, gone: idsOf(change).removed });

/** The numbers that were a part's before the edits and are a new part's after them. */
export function givenAgain(edits: readonly Did[]): number[] {
  const fresh = new Set<number>(), lost = new Set<number>();
  for (const { made, gone } of edits) {
    for (const id of gone) if (!fresh.delete(id)) lost.add(id);
    for (const id of made) fresh.add(id);
  }
  return [...lost].filter((id) => fresh.has(id)).sort((a, b) => a - b);
}

const listOf = (v: unknown): unknown[] => (Array.isArray(v) ? v : [v]);
const field = (v: unknown, k: string): unknown => (v !== null && typeof v === 'object' ? (v as Record<string, unknown>)[k] : undefined);
/** The edits that take a part they name away. */
const TAKES: Readonly<Record<string, (a: readonly unknown[]) => unknown[]>> = {
  deletePart: (a) => [a[0]],
  joinParts: (a) => listOf(a[1]).filter((id) => id !== a[0]),
  filletParts: (a) => [a[1]],
  bridge: (a) => [field(a[2], 'part')],
  cutPart: (a) => (field(a[2], 'mode') === 'union' ? [field(a[1], 'part')] : []),
};
/** Those of `changed` that edits with no trial took away by name: the part there now is a new one. */
export function againByName(edits: readonly Edit[], changed: readonly number[]): number[] {
  if (edits.length < 2 || !changed.length) return [];
  const taken = new Set(edits.flatMap((e) => (Array.isArray(e?.args) && Object.hasOwn(TAKES, e.op) ? TAKES[e.op]!(e.args) : [])));
  return changed.filter((id) => taken.has(id));
}

/** `change` with the numbers `again` as parts that went and parts that are new. */
export function withAgain(change: ChangeEvent, again: readonly number[]): ChangeEvent {
  if (!again.length || change.kind === 'companion') return change;
  const { added, removed, changed } = idsOf(change);
  return { ...change, added: [...added, ...again].sort((a, b) => a - b), removed: [...removed, ...again].sort((a, b) => a - b), changed: changed.filter((id) => !again.includes(id)) } as ChangeEvent;
}
