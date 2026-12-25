// SPDX-License-Identifier: MIT
// The document worker's heap (Task 9 fix round 2, the owner's ruling of 2026-12-14): a share of the machine's memory
// between a floor and Electron's per-isolate ceiling, given to the worker thread as its old-generation limit; and an
// out-of-memory stop told as such.
import { describe, expect, it } from 'vitest';
import { DOC_HEAP_CEILING_MB, DOC_HEAP_FLOOR_MB, docWorkerHeapMb, docWorkerOptions, startDocWorker } from '../src/main/doc-worker-memory';
import { DocWorkers, type WorkerLike } from '../src/main/doc-workers';
import { asTab } from '../src/main/tabs';
import { TEXT } from '../src/shared/text';

const GB = 2 ** 30;

describe("the document worker's heap", () => {
  it('is half the machine memory, at least the floor and at most the ceiling', () => {
    expect(DOC_HEAP_FLOOR_MB).toBe(2048);
    expect(DOC_HEAP_CEILING_MB).toBe(4096);
    expect(docWorkerHeapMb(4 * GB)).toBe(2048);
    expect(docWorkerHeapMb(6 * GB)).toBe(3072);
    expect(docWorkerHeapMb(8 * GB)).toBe(4096);
    expect(docWorkerHeapMb(32 * GB)).toBe(4096);
    expect(docWorkerHeapMb(2 * GB)).toBe(2048);
    expect(docWorkerHeapMb(Number.NaN)).toBe(2048);
  });

  it('the worker is created with it as its old-generation limit', () => {
    expect(docWorkerOptions(8 * GB)).toEqual({ resourceLimits: { maxOldGenerationSizeMb: 4096 } });
    const made: [string, unknown][] = [];
    const fake = { postMessage() {}, on() {}, terminate: async () => 0 } as WorkerLike;
    const w = startDocWorker('doc-worker.mjs', (file, options) => (made.push([file, options]), fake), 6 * GB);
    expect(w).toBe(fake);
    expect(made).toEqual([['doc-worker.mjs', { resourceLimits: { maxOldGenerationSizeMb: 3072 } }]]);
  });
});

describe('a document worker that runs out of memory', () => {
  it('is told as running out of memory, to the page and to a waiting Claude call, and a new one starts', async () => {
    const handlers = new Map<string, (a: unknown) => void>();
    const docs: WorkerLike[] = [];
    const lost: string[] = [];
    const w = new DocWorkers({
      spawnDoc: () => {
        const d = { postMessage() {}, on: (ev: string, fn: (a: unknown) => void) => void handlers.set(ev, fn), terminate: async () => 0 } as WorkerLike;
        docs.push(d);
        return d;
      },
      spawnCheck: () => ({ postMessage() {}, on() {}, terminate: async () => 0 }) as WorkerLike,
      channel: () => ({ a: 'a', b: 'b' }),
      toPage: () => {},
      lost: (_id, reason) => lost.push(reason),
      now: () => 0,
    });
    const T = asTab(1);
    w.add(T);
    const call = w.tool(T, 'import_mesh', {});
    const err = Object.assign(new Error('Worker terminated due to reaching memory limit: JS heap out of memory'), { code: 'ERR_WORKER_OUT_OF_MEMORY' });
    handlers.get('error')!(err);
    await expect(call).rejects.toThrow(TEXT.claude.workerOutOfMemory);
    expect(lost).toEqual([TEXT.document.outOfMemory]);
    expect(docs.length).toBe(2);
  });
});
