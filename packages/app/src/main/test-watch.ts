// SPDX-License-Identifier: MIT
// A guard for test runs: when the smoke test launches the app it passes its own process id in DRYDOCK_WATCH_PID, and
// main checks every second that the process is still there. When it is gone (the runner was killed or cut off before
// its hooks could close the app), main exits at once, with no save question. It is armed only in an unpackaged app
// started with the smoke test's settings folder (DRYDOCK_USER_DATA) as well, so the app people use never watches.

/** The pids to watch: those DRYDOCK_WATCH_PID names, only when the app isn't packaged and DRYDOCK_USER_DATA is set. */
export function guardPids(env: Record<string, string | undefined>, packaged: boolean): number[] {
  if (packaged || !env['DRYDOCK_USER_DATA']) return [];
  return watchedPids(env);
}

/** The process ids to watch, from the environment: positive whole numbers, comma-separated. Empty when unset or malformed. */
export function watchedPids(env: Record<string, string | undefined>): number[] {
  const raw = env['DRYDOCK_WATCH_PID'];
  if (raw === undefined || !/^[0-9]+(,[0-9]+)*$/.test(raw)) return [];
  const pids = raw.split(',').map(Number);
  return pids.every((p) => p > 0) ? pids : [];
}

/** Whether process `pid` exists: signal 0 tests it without touching it. EPERM means it exists but isn't ours to signal. */
export function isAlive(pid: number, kill: (pid: number, signal: number) => unknown = process.kill.bind(process)): boolean {
  try {
    kill(pid, 0);
    return true;
  } catch (err) {
    return (err as NodeJS.ErrnoException).code === 'EPERM';
  }
}

/**
 * Calls `exit` once, at the first tick that finds any of `pids` gone. `every` runs its function on a timer and returns its
 * stop; main passes setInterval at 1 s, tests their own ticker. Returns the stop.
 */
export function watchLauncher(
  pids: readonly number[],
  o: { alive: (pid: number) => boolean; exit: () => void; every: (fn: () => void) => () => void },
): () => void {
  let done = false;
  const stop = o.every(() => {
    if (done || pids.every((p) => o.alive(p))) return;
    done = true;
    stop();
    o.exit();
  });
  return stop;
}
