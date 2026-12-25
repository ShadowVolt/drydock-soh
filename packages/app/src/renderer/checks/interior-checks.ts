// SPDX-License-Identifier: MIT
// The check results as the Launch tab shows them: the design's own problems but for those a room's record answers (a low
// ceiling in a crawlspace), and the interior's. The check worker has no record of rooms, so the document worker is asked
// for the list after each result (the question 'problems'). Until its answer is here the list before stays, dimmed, so no
// row goes and comes back. Asked from the page's start (problems.ts), as the
// number on the tab counts them.
import * as api from '@drydock-soh/core/api';
import type { ChecksState, DocumentHost } from '../document';
import { Follower } from '../interior/follow';

type Result = NonNullable<ChecksState['result']>;

let of: { readonly host: DocumentHost; readonly from: Result; readonly merged: Result } | null = null;
let hostNow: (() => DocumentHost) | null = null;
const listeners = new Set<() => void>();
const tell = (): void => {
  for (const fn of [...listeners]) fn();
};

const follower = new Follower<'problems'>({
  host: () => hostNow!(),
  ask: () => {
    const r = hostNow!().checks.result;
    return r ? { kind: 'problems', checks: r.problems } : null;
  },
  got: (problems) => {
    const host = hostNow!();
    const from = host.checks.result;
    if (!from) return;
    of = { host, from, merged: { ...from, problems: [...problems] } };
    tell();
  },
  failed: (why) => {
    console.warn(`the interior's problems were refused: ${why}`);
    const host = hostNow!();
    if (host.checks.result) of = { host, from: host.checks.result, merged: host.checks.result };
    tell();
  },
});

/** Begins to follow the open design; `host` is read at each use. Called again, it asks anew: the checks or the design changed. */
export function followInterior(host: () => DocumentHost): void {
  hostNow = host;
  follower.changed();
}

/** The checks of `host` with the interior's among them; the check worker's own while nobody follows. */
export function shownChecks(host: DocumentHost): ChecksState {
  const c = host.checks;
  if (!hostNow || !c.result) return c;
  if (of?.host !== host) return { ...c, updating: true };
  return of.from === c.result ? { ...c, result: of.merged } : { ...c, result: of.merged, updating: true };
}

const causesOf = new WeakMap<Result, { readonly ignored: api.Companion['ignored']; readonly found: api.ProblemCauses | null }>();

/** The causes of the checks shown, with what the user ignores apart (api.problemCauses); null without a result. */
export function shownCauses(host: DocumentHost): api.ProblemCauses | null {
  const r = shownChecks(host).result;
  if (!r) return null;
  // Something ignored or brought back parts the same result anew, before the next check is there.
  const { ignored } = host.companion;
  const had = causesOf.get(r);
  if (had && had.ignored === ignored) return had.found;
  let found: api.ProblemCauses | null = null;
  try {
    found = api.problemCauses(host.design, host.companion, r.problems);
  } catch (e) {
    console.warn(`the causes of the problems were refused: ${e instanceof Error ? e.message : String(e)}`);
  }
  causesOf.set(r, { ignored, found });
  return found;
}

/** What the user ignores changed: whoever shows or counts the causes asks for them again. */
export const ignoredChanged = tell;

/** Calls `fn` when shownChecks has something new beside the host's own word (onChecks); answers what stops it. */
export function onShownChecks(fn: () => void): () => void {
  listeners.add(fn);
  return () => void listeners.delete(fn);
}
