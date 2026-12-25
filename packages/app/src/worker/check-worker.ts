// SPDX-License-Identifier: MIT
// The check worker thread: the checks of one design, on the port main gives it in workerData.port (the other end goes to
// the document worker). It keeps its own copy of the design from the loads and patches it is sent, and checks that. The
// slowest check runs in one more thread of this same file, started for it and ended after it (exact-checks.ts).
import { Worker, parentPort, workerData, type MessagePort } from 'node:worker_threads';
import * as api from '@drydock-soh/core/api';
import { coreModule, isReady, useCoreSync } from '@drydock-soh/core-rs';
import type { CheckMirrorJob } from '../shared/doc-protocol';
import { ExactChecks, exactCheck, type ExactAnswer, type ExactAsk } from './exact-checks';

/** What the thread of its own is given: its check, and the core compiled here, when that runs. */
interface ExactData {
  readonly exact: ExactAsk;
  readonly core: WebAssembly.Module | null;
}

function runExact(d: ExactData): void {
  if (d.core) useCoreSync(d.core);
  parentPort!.postMessage(exactCheck(api, d.exact) satisfies ExactAnswer);
}

function startExact(exact: ExactAsk, done: (a: ExactAnswer) => void): { end(): void } {
  const worker = new Worker(new URL(import.meta.url), { workerData: { exact, core: isReady() ? coreModule() : null } satisfies ExactData });
  let over = false;
  const once = (a: ExactAnswer): void => {
    if (over) return;
    over = true;
    void worker.terminate();
    done(a);
  };
  worker.on('message', once);
  worker.on('error', (e: unknown) => once({ ok: false, error: `the exact size couldn't be worked out: ${e instanceof Error ? e.message : String(e)}` }));
  worker.on('exit', () => once({ ok: false, error: "the exact size couldn't be worked out: its thread stopped" }));
  return {
    end: () => {
      over = true;
      void worker.terminate();
    },
  };
}

const data = workerData as { port: MessagePort } | ExactData;
if ('exact' in data) runExact(data);
else {
  const { port } = data;
  const checks = new ExactChecks({ api, post: (a) => port.postMessage(a), now: () => performance.now(), start: startExact });
  port.on('message', (j: CheckMirrorJob) => checks.handle(j));
}
