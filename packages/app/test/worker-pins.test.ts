// SPDX-License-Identifier: MIT
// main.js pins the worker threads' files: a worker whose file isn't the one built with it is never started.
import { createHash } from 'node:crypto';
import { appendFileSync, existsSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { DocWorkers, type WorkerLike } from '../src/main/doc-workers';
import { asTab } from '../src/main/tabs';
import { PINNED_WORKERS, refusedWorker, startPinned, workerIntact, workersIntact } from '../src/main/worker-pins';
import { TEXT } from '../src/shared/text';

const sha = (b: string | Buffer): string => createHash('sha256').update(b).digest('hex');

describe("the workers' pins", () => {
  let dir: string;
  beforeEach(() => {
    dir = mkdtempSync(join(tmpdir(), 'drydock-pins-'));
  });
  afterEach(() => rmSync(dir, { recursive: true, force: true }));

  it('a worker file is intact only when its SHA-256 is the pinned one', () => {
    const file = join(dir, 'doc-worker.mjs');
    writeFileSync(file, 'the worker');
    const pin = sha('the worker');
    expect(workerIntact(file, pin)).toBe(true);
    // One byte added after the build: refused.
    appendFileSync(file, ' ');
    expect(workerIntact(file, pin)).toBe(false);
    writeFileSync(file, 'the worker');
    // No pin (a main.js built without them), a pin of another shape, a missing file: refused.
    expect(workerIntact(file, undefined)).toBe(false);
    expect(workerIntact(file, pin.toUpperCase())).toBe(false);
    expect(workerIntact(join(dir, 'gone.mjs'), pin)).toBe(false);
  });

  it("the app's start check passes only when every pinned file is the built one", () => {
    const fileOf = (w: string): string => join(dir, w);
    const pins: Record<string, string> = {};
    for (const w of PINNED_WORKERS) {
      writeFileSync(fileOf(w), `the ${w}`);
      pins[w] = sha(`the ${w}`);
    }
    expect(workersIntact(fileOf, pins)).toBe(true);
    for (const w of PINNED_WORKERS) {
      // One byte added to any one of them: the start is refused.
      appendFileSync(fileOf(w), ' ');
      expect(workersIntact(fileOf, pins), w).toBe(false);
      writeFileSync(fileOf(w), `the ${w}`);
      // A pin missing for one of them (a main.js built without it): refused.
      const { [w]: _gone, ...fewer } = pins;
      expect(workersIntact(fileOf, fewer), w).toBe(false);
    }
    expect(workersIntact(fileOf, pins)).toBe(true);
    // main.ts runs it first in start(), before the location is recorded or a window made.
    const main = readFileSync(fileURLToPath(new URL('../src/main/main.ts', import.meta.url)), 'utf8');
    const body = main.slice(main.indexOf('function start(): void {'));
    expect(body.indexOf('if (!workersIntact(workerFile, WORKER_SHA256))')).toBeGreaterThan(0);
    expect(body.indexOf('if (!workersIntact(workerFile, WORKER_SHA256))')).toBeLessThan(body.indexOf('recordAppLocation('));
    expect(body.indexOf('if (!workersIntact(workerFile, WORKER_SHA256))')).toBeLessThan(body.indexOf('new WindowRegistry('));
  });

  it('a changed worker is never started: a stand-in reports the plain message and stops, and DocWorkers gives up on it', async () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => undefined);
    const file = join(dir, 'doc-worker.mjs');
    writeFileSync(file, 'the worker');
    const pin = sha('the worker');
    const started: string[] = [];
    const logged: string[] = [];
    const real = (): WorkerLike => ({ postMessage: () => undefined, on: () => undefined, terminate: async () => 0 });
    startPinned(file, pin, (f) => (started.push(f), real()), (m) => logged.push(m));
    expect(started).toEqual([file]);
    appendFileSync(file, '// added');
    const refused = startPinned(file, pin, (f) => (started.push(f), real()), (m) => logged.push(m));
    expect(started).toEqual([file]);
    expect(logged).toHaveLength(1);
    expect(logged[0]).toContain(TEXT.app.changedFiles);
    const said = await new Promise<{ error: unknown; exit: unknown }>((resolve) => {
      let error: unknown;
      refused.on('error', (e) => (error = e));
      refused.on('exit', (code) => resolve({ error, exit: code }));
    });
    expect((said.error as Error).message).toBe(TEXT.app.changedFiles);
    expect(said.exit).toBe(1);

    // In DocWorkers it is a worker that can't load: started again a few times, then the window is told.
    const lost: string[] = [];
    let clock = 0;
    const w = new DocWorkers({
      spawnDoc: () => refusedWorker(),
      spawnCheck: () => refusedWorker(),
      channel: () => ({ a: 1, b: 2 }),
      toPage: () => undefined,
      lost: (_id, reason) => lost.push(reason),
      now: () => (clock += 1000),
    });
    w.add(asTab(1));
    for (let i = 0; i < 20 && lost.at(-1) !== TEXT.document.workerKeepsStopping; i++) await new Promise((r) => setImmediate(r));
    expect(lost.at(-1)).toBe(TEXT.document.workerKeepsStopping);
    expect(lost.some((r) => r.includes(TEXT.app.changedFiles))).toBe(true);
    warn.mockRestore();
  });

  it("the launcher checks the same workers, and the message is plain: no path, no em dash", () => {
    const { WORKERS } = createRequire(import.meta.url)('../launcher/drydock-mcp-app-core.cjs') as { WORKERS: string[] };
    expect(WORKERS).toEqual([...PINNED_WORKERS]);
    // The doc worker loads the script sandbox's QuickJS module from beside it, so that file is pinned as well.
    expect(PINNED_WORKERS).toContain('emscripten-module.wasm');
    expect(TEXT.app.changedFiles).not.toContain('—');
    expect(TEXT.app.changedFiles).not.toMatch(/[\\/]/);
  });

  const main = fileURLToPath(new URL('../dist/main/main.js', import.meta.url));
  /**
   * Whether dist/main/main.js was built from the files that decide its pins as they are now: built after each was last
   * written. A checkout writes the files it changes, so a dist/ left from another commit (the Linux machine's test runs
   * don't build the app) counts as stale, and so does one from before an edit here.
   */
  const builtFromThese = (): boolean => {
    if (!existsSync(main)) return false;
    const built = statSync(main).mtimeMs;
    const decide = ['../package.json', '../vite.main.config.ts', '../vite.worker.config.ts', '../src/main/worker-pins.ts'];
    return decide.every((f) => statSync(fileURLToPath(new URL(f, import.meta.url))).mtimeMs <= built);
  };
  it.runIf(builtFromThese())('the built main.js pins the workers built beside it', () => {
    const text = readFileSync(main, 'utf8');
    for (const w of PINNED_WORKERS) {
      expect(text).toContain(`"${w}": "${sha(readFileSync(fileURLToPath(new URL(`../dist/main/${w}`, import.meta.url))))}"`);
    }
  });
});
