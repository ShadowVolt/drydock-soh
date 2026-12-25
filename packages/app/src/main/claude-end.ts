// SPDX-License-Identifier: MIT
// Ends Claude Code with every process under it. Closing its terminal isn't enough: what it starts for a command has, on
// Windows, a hidden console of its own, and on Linux often a session of its own, and lives on. It is done at once and
// waited for, since a window's end may be the end of Drydock, and before the terminal closes: once Claude is gone, nothing
// says any more which processes were its. One whose parent has already ended can't be found, on either system.
import { spawnSync } from 'node:child_process';
import { readFileSync, readdirSync } from 'node:fs';
import { win32 } from 'node:path';

/** Every process under `root`, itself first, from each process's parent. */
export function treeOf(root: number, parents: ReadonlyMap<number, number>): number[] {
  const under = new Map<number, number[]>();
  for (const [pid, parent] of parents) under.set(parent, [...(under.get(parent) ?? []), pid]);
  const out = [root];
  const seen = new Set(out);
  for (let i = 0; i < out.length; i++) {
    for (const pid of under.get(out[i]!) ?? []) {
      if (seen.has(pid)) continue;
      seen.add(pid);
      out.push(pid);
    }
  }
  return out;
}

/** The parent in a line of /proc/<pid>/stat; the program's name before it may hold spaces and parentheses. */
export function parentIn(stat: string): number | null {
  const m = /^\s*\S\s+(\d+)/.exec(stat.slice(stat.lastIndexOf(')') + 1));
  return m ? Number(m[1]) : null;
}

function parentsNow(): Map<number, number> {
  const out = new Map<number, number>();
  for (const name of readdirSync('/proc')) {
    if (!/^\d+$/.test(name)) continue;
    try {
      const parent = parentIn(readFileSync(`/proc/${name}/stat`, 'utf8'));
      if (parent !== null) out.set(Number(name), parent);
    } catch {
      // It ended meanwhile.
    }
  }
  return out;
}

/** Ends process `pid` and all under it, now. Says what went wrong, or null. */
export function endTree(pid: number, platform: NodeJS.Platform = process.platform): string | null {
  // 0 and below, and 1, mean other things than a process of ours.
  if (!Number.isInteger(pid) || pid <= 1 || pid === process.pid) return `${pid} isn't a process of Claude's`;
  if (platform === 'win32') {
    const taskkill = win32.join(process.env.SystemRoot ?? 'C:\\Windows', 'System32', 'taskkill.exe');
    const r = spawnSync(taskkill, ['/PID', String(pid), '/T', '/F'], { windowsHide: true, stdio: 'ignore', timeout: 5000 });
    if (r.error) return r.error.message;
    // 128: there was no such process any more.
    return r.status === 0 || r.status === 128 ? null : `taskkill ended with ${String(r.status)}`;
  }
  let all = [pid];
  let wrong: string | null = null;
  try {
    all = treeOf(pid, parentsNow());
  } catch (e) {
    wrong = e instanceof Error ? e.message : String(e);
  }
  for (const p of all) {
    try {
      process.kill(p, 'SIGKILL');
    } catch {
      // It ended meanwhile.
    }
  }
  return wrong;
}
