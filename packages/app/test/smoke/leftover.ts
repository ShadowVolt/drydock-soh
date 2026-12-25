// SPDX-License-Identifier: MIT
// What the smoke tests share to leave no Electron behind: killing an app's whole process tree, and listing the Electron
// processes still running from this checkout's own binary (app.smoke.test.ts, view-probe.smoke.test.ts).
import { spawnSync, type ChildProcess } from 'node:child_process';
import { createRequire } from 'node:module';

/** Every process below `pid`, read from ps (not Windows). */
function descendants(pid: number): number[] {
  const out = spawnSync('ps', ['-eo', 'pid=,ppid='], { encoding: 'utf8' }).stdout ?? '';
  const kids = new Map<number, number[]>();
  for (const line of out.split(/\r?\n/)) {
    const [c, parent] = line.trim().split(/\s+/).map(Number);
    if (!c || parent === undefined || Number.isNaN(parent)) continue;
    kids.set(parent, [...(kids.get(parent) ?? []), c]);
  }
  const all: number[] = [];
  const todo = [pid];
  while (todo.length) {
    for (const c of kids.get(todo.pop()!) ?? []) {
      all.push(c);
      todo.push(c);
    }
  }
  return all;
}
const alive = (pid: number): boolean => {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
};

/**
 * Kills the app and everything it started, and waits until the main process and its children are gone (at most 5 s).
 * On Windows, kill('SIGKILL') ends one process and returns at once, so Electron's children can stay with the window up:
 * taskkill /T /F ends the tree. Elsewhere each child found under the app is killed too and waited for, since a child
 * still writing to the app's data folder makes removing that folder fail with ENOTEMPTY (seen on the box).
 */
export async function killTree(p: ChildProcess): Promise<void> {
  const pid = p.pid;
  if (pid === undefined || p.exitCode !== null || p.signalCode !== null) return;
  const exited = new Promise<void>((r) => p.once('exit', () => r()));
  let kids: number[] = [];
  if (process.platform === 'win32') spawnSync('taskkill', ['/PID', String(pid), '/T', '/F'], { stdio: 'ignore' });
  else {
    kids = descendants(pid);
    p.kill('SIGKILL');
    for (const k of kids) {
      try {
        process.kill(k, 'SIGKILL');
      } catch {
        // already gone
      }
    }
  }
  const until = Date.now() + 5_000;
  await Promise.race([exited, new Promise<void>((r) => setTimeout(r, 5_000))]);
  while (kids.some(alive) && Date.now() < until) await new Promise((r) => setTimeout(r, 100));
  if (p.exitCode === null && p.signalCode === null) console.warn(`the app (pid ${pid}) was still running 5 s after it was killed`);
  const left = kids.filter(alive);
  if (left.length) console.warn(`the app's processes ${left.join(', ')} were still running 5 s after it was killed`);
}

/** Electron processes started from this checkout's own Electron binary, but for those of a run beside this one (on Windows), as "pid path" lines. */
export function electronsFromHere(): string[] {
  const exe = (createRequire(import.meta.url)('electron') as string).toLowerCase();
  if (process.platform === 'win32') {
    const ps = 'Get-CimInstance Win32_Process | ForEach-Object { "$($_.ProcessId) $($_.ParentProcessId) $($_.ExecutablePath)" }';
    const out = spawnSync('powershell', ['-NoProfile', '-NonInteractive', '-Command', ps], { encoding: 'utf8' }).stdout ?? '';
    const all = new Map(out.split(/\r?\n/).map((l) => /^(\d+) (\d+) (.*)$/.exec(l)).filter((m) => m !== null).map((m) => [Number(m[1]), { parent: Number(m[2]), path: m[3]! }]));
    const ours = (path: string): boolean => path.toLowerCase() === exe;
    // Worktrees share one Electron. An app whose starter still lives and isn't this process is another run's.
    const others = (pid: number): boolean => {
      let p = all.get(pid);
      while (p && ours(p.path)) {
        if (p.parent === process.pid) return false;
        p = all.get(p.parent);
      }
      return p !== undefined;
    };
    return [...all].filter(([pid, p]) => ours(p.path) && !others(pid)).map(([pid, p]) => `${pid} ${p.path}`);
  }
  const out = spawnSync('ps', ['-eo', 'pid=,args='], { encoding: 'utf8' }).stdout ?? '';
  return out.split('\n').filter((l) => l.toLowerCase().includes(exe));
}

/** electronsFromHere once it is empty, or as it still is after 45 s (on a busy PC an exiting app's GPU process has taken 40). */
export async function settledElectrons(): Promise<string[]> {
  const until = Date.now() + 45_000;
  for (;;) {
    const left = electronsFromHere();
    if (left.length === 0 || Date.now() > until) return left;
    await new Promise((r) => setTimeout(r, 250));
  }
}
