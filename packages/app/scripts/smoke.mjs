// SPDX-License-Identifier: MIT
// The smoke tests in several runs side by side (`npm run test:smoke`), each with apps and folders of its own, as every case has anyway.
// One after another they take half an hour, most of it waiting for an app to start and draw. DRYDOCK_SMOKE_RUNS says how many at once
// (4 to begin with, each some 0.7 GB); 1 runs them as `vitest run --config vitest.smoke.config.ts` does. Names of cases may follow, to run only those.
import { spawn } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { constants, setPriority, tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const app = fileURLToPath(new URL('..', import.meta.url));
const vitest = fileURLToPath(new URL('../../../node_modules/vitest/vitest.mjs', import.meta.url));
const config = ['--config', 'vitest.smoke.config.ts'];
const runs = Math.max(1, Math.min(8, Number(process.env.DRYDOCK_SMOKE_RUNS ?? 4) || 4));
const wanted = process.argv.slice(2);
const dir = mkdtempSync(join(tmpdir(), 'drydock-smoke-runs-'));

/** Runs vitest and answers its exit code and what it wrote. */
const run = (args) =>
  new Promise((done) => {
    const p = spawn(process.execPath, [vitest, ...args], { cwd: app, env: process.env, windowsHide: true });
    // Below the user's own programs, which the apps it starts take over from it.
    if (p.pid) setPriority(p.pid, constants.priority.PRIORITY_BELOW_NORMAL);
    let out = '';
    p.stdout.on('data', (b) => (out += b));
    p.stderr.on('data', (b) => (out += b));
    p.on('close', (code) => done({ code: code ?? 1, out }));
  });

const list = join(dir, 'list.json');
const listed = await run(['list', ...config, `--json=${list}`]);
if (listed.code) {
  console.error(listed.out);
  process.exit(1);
}
const cases = JSON.parse(readFileSync(list, 'utf8')).filter((c) => !wanted.length || wanted.some((w) => c.name.includes(w)));
// By place, not by name: a loop's cases share a line and stay together. Dealt out in turn, so that long cases that stand together in a file go to different runs.
const places = [...new Set(cases.map((c) => `${c.file}:${c.location.line}`))];
const shares = Array.from({ length: Math.min(runs, places.length) }, (_, k) => places.filter((_p, i) => i % runs === k));
const began = Date.now();
const reports = await Promise.all(
  shares.map(async (share, k) => {
    const report = join(dir, `run-${k}.json`);
    const r = await run(['run', ...config, ...share, '--reporter=json', `--outputFile=${report}`]);
    try {
      return JSON.parse(readFileSync(report, 'utf8'));
    } catch {
      console.error(`Run ${k + 1} gave no report:\n${r.out.slice(-3000)}`);
      return null;
    }
  }),
);
const all = reports.flatMap((r) => (r ? r.testResults.flatMap((f) => f.assertionResults) : []));
const failed = all.filter((t) => t.status === 'failed');
for (const t of failed) console.log(`FAIL ${t.fullName}\n     ${(t.failureMessages[0] ?? '').split('\n').slice(0, 3).join('\n     ')}`);
const passed = all.filter((t) => t.status === 'passed');
// What neither passed nor failed: cases that skip themselves for want of a sample or a graphics card. Named, so that a case that quietly stopped running is seen.
const ran = new Set([...passed, ...failed].map((t) => t.title));
const idle = cases.filter((c) => !ran.has(c.name.split(' > ').at(-1)));
for (const c of idle) console.log(`not run: ${c.name}`);
console.log(`${passed.length} passed, ${failed.length} failed, ${idle.length} not run, of ${cases.length}; ${shares.length} runs side by side, ${Math.round((Date.now() - began) / 1000)} s`);
rmSync(dir, { recursive: true, force: true });
// A run without its report, or one in which hardly anything ran, is no pass.
process.exit(failed.length || reports.includes(null) || passed.length < cases.length / 2 ? 1 : 0);
