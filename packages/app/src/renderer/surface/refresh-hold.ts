// SPDX-License-Identifier: MIT
// One action on the Surface tab can change several things the panels follow (a row click sets the row, then the pick, and
// in edit mode the mode and the face pick too), and each change used to rebuild the UV editor and the Finish panel. An
// action that does several wraps them in `holdRefreshes`; a panel that follows them asks `refreshOnce`, so it rebuilds
// once, at the end, for the last state. Outside a hold `refreshOnce` runs at once, as before. No DOM.

let holding = 0;
const queued = new Map<object, () => void>();

/**
 * Runs `fn`; the refreshes asked through `refreshOnce` meanwhile run once each when it ends (also when it throws). One
 * that throws doesn't stop the ones after it: every one runs, and the first error is thrown at the end unless `fn` threw already.
 */
export function holdRefreshes<T>(fn: () => T): T {
  holding++;
  let threw = true;
  try {
    const r = fn();
    threw = false;
    return r;
  } finally {
    if (--holding === 0) {
      const run = [...queued.values()];
      queued.clear();
      let first: { error: unknown } | null = null;
      for (const r of run) {
        try {
          r();
        } catch (error) {
          first ??= { error };
        }
      }
      if (first && !threw) throw first.error;
    }
  }
}

/** Runs `refresh` now, or, inside `holdRefreshes`, once when the hold ends however often it was asked for (`key` says which). */
export function refreshOnce(key: object, refresh: () => void): void {
  if (holding === 0) return refresh();
  queued.set(key, refresh);
}
