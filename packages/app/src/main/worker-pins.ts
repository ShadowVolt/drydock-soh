// SPDX-License-Identifier: MIT
// The worker threads' files run with full Node, and they sit beside main.js as plain files (unpacked from app.asar when
// packaged). The build writes each one's SHA-256 into main.js (vite.main.config.ts), so main.js pins them: a worker
// whose file is not the one built with this main.js is never started. No Electron here: main.ts passes the files.
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { TEXT } from '../shared/text';
import type { WorkerLike } from './doc-workers';

/**
 * The files the build pins, by name (the launcher's WORKERS lists the same): the two workers, the script sandbox's
 * QuickJS module, which the doc worker loads from beside it, and the core in Rust, which any of them may (vite-core.ts).
 */
export const PINNED_WORKERS = ['doc-worker.mjs', 'check-worker.mjs', 'emscripten-module.wasm', 'core-rs.wasm'] as const;
export type PinnedWorker = (typeof PINNED_WORKERS)[number];

/** A file's SHA-256 in hex, or null when it can't be read. */
export function fileSha256(file: string, read: (f: string) => Buffer = readFileSync): string | null {
  try {
    return createHash('sha256').update(read(file)).digest('hex');
  } catch {
    return null;
  }
}

/** Whether `file` is the one the build pinned (`expected`, its SHA-256); never when there is no pin. */
export function workerIntact(file: string, expected: string | undefined, read?: (f: string) => Buffer): boolean {
  return typeof expected === 'string' && /^[0-9a-f]{64}$/.test(expected) && fileSha256(file, read) === expected;
}

/**
 * The app's start check: whether every pinned file (PINNED_WORKERS, each at `fileOf(name)`) is the one the build pinned
 * in `pins`. main.ts calls it first thing in start(), before any window or record, and quits when it is false.
 */
export function workersIntact(fileOf: (name: PinnedWorker) => string, pins: Partial<Record<PinnedWorker, string>>, read?: (f: string) => Buffer): boolean {
  return PINNED_WORKERS.every((w) => workerIntact(fileOf(w), pins[w], read));
}

/**
 * A worker that was refused: it reports TEXT.app.changedFiles as an error and stops, as a worker that can't load
 * would, so DocWorkers handles it the same way (and gives up after its restarts).
 */
export function refusedWorker(): WorkerLike {
  const handlers: { error: ((a: unknown) => void)[]; exit: ((a: unknown) => void)[] } = { error: [], exit: [] };
  setImmediate(() => {
    for (const fn of handlers.error) fn(new Error(TEXT.app.changedFiles));
    for (const fn of handlers.exit) fn(1);
  });
  return {
    postMessage: () => undefined,
    on: (ev, fn) => {
      if (ev === 'error' || ev === 'exit') handlers[ev].push(fn);
    },
    terminate: async () => 1,
  };
}

/** Starts the worker at `file` with `start` only when its file is the pinned one; otherwise a refusedWorker. */
export function startPinned(file: string, expected: string | undefined, start: (file: string) => WorkerLike, log: (m: string) => void): WorkerLike {
  if (workerIntact(file, expected)) return start(file);
  log(`a worker's file isn't the one this build pinned, so it wasn't started: ${TEXT.app.changedFiles}`);
  return refusedWorker();
}
