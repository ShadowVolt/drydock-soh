// SPDX-License-Identifier: MIT
// The document worker's heap. The worker thread gets an old-generation limit of half the machine's memory,
// at least DOC_HEAP_FLOOR_MB and at most DOC_HEAP_CEILING_MB. No Electron here: main.ts passes how to make the Worker.
import { totalmem } from 'node:os';
import type { WorkerLike } from './doc-workers';

/**
 * The most a worker's old generation can have in Electron: 4096 MB. Electron's V8 keeps every isolate's heap in a
 * 4 GB pointer-compression cage, so a larger limit is not given: asked for 8192 or 16384 MB, a worker thread under
 * Electron 45 reports a heap_size_limit of 4192 MB, the same as when nothing is asked (measured 2026-12-14; plain
 * Node gives the larger limit).
 */
export const DOC_HEAP_CEILING_MB = 4096;

/**
 * The least: 2048 MB, about what V8 gives by itself on a machine with 8 GB or less, so the limit is never set below
 * the default. A 450,000-triangle import (about 91 % of the game's limit) peaked at about 1.6 GB of heap in Electron's
 * Node.
 */
export const DOC_HEAP_FLOOR_MB = 2048;

/**
 * The worker's old-generation limit in MB for a machine of `totalBytes` of memory: half of it, between the floor and the
 * ceiling. Half leaves the rest for the system, the windows' renderers and the GPU. A 1.5 million-triangle import
 * (about 300 % of the game's limit) took 3.67 GB of heap in Electron's Node, so machines of 8 GB and more get room for
 * it; smaller ones get what they can spare.
 */
export function docWorkerHeapMb(totalBytes: number): number {
  const half = Number.isFinite(totalBytes) && totalBytes > 0 ? Math.floor(totalBytes / 2 ** 20 / 2) : 0;
  return Math.min(DOC_HEAP_CEILING_MB, Math.max(DOC_HEAP_FLOOR_MB, half));
}

/** The Worker options a document worker is started with on a machine of `totalBytes`. */
export function docWorkerOptions(totalBytes: number): { resourceLimits: { maxOldGenerationSizeMb: number } } {
  return { resourceLimits: { maxOldGenerationSizeMb: docWorkerHeapMb(totalBytes) } };
}

/** Starts the document worker in `file` with `make` (node:worker_threads' Worker in main.ts) and its heap limit. */
export function startDocWorker(
  file: string,
  make: (file: string, options: ReturnType<typeof docWorkerOptions>) => WorkerLike,
  totalBytes: number = totalmem(),
): WorkerLike {
  return make(file, docWorkerOptions(totalBytes));
}
