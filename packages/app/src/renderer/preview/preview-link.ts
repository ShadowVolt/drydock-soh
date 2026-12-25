// SPDX-License-Identifier: MIT
// Where Preview's ship runs, as the rest of the page sees it: a port to send to and one that listens. START is the one line
// that says which: a worker, or the page itself. Reasons for each: core-rs/rust/src/preview/OUTLINE.md, "The thread".
import { coreModule } from '@drydock-soh/core-rs';
import type { PreviewAsk, PreviewSays, PreviewStart } from '../../shared/preview-protocol';
import { coreCalls, PreviewRunner } from '../../worker/preview-runner';

export interface PreviewPort {
  /** In the page the answer has been heard before this returns; from a worker it comes later. */
  post(m: PreviewAsk): void;
  /** Ends the run and gives its memory back. Nothing is heard from then on. Again: nothing. */
  end(): void;
}
/** Starts one. `hear` is never called before it returns. A worker that can't start or stops says 'lost'. */
export type StartPreview = (hear: (m: PreviewSays) => void) => PreviewPort;

/** In a worker of the page's own, with a core and a memory of its own. */
export const inWorker: StartPreview = (hear) => {
  let over = false;
  // The bundler makes a file of its own of this and writes its address here (vite.renderer.config.ts, worker).
  const worker = new Worker(new URL('../../worker/preview-worker.ts', import.meta.url), { type: 'module', name: 'preview' });
  const end = (): void => {
    over = true;
    worker.terminate();
  };
  const lost = (reason: string): void => {
    if (over) return;
    end();
    hear({ type: 'lost', reason });
  };
  worker.addEventListener('message', (e: MessageEvent<PreviewSays>) => {
    if (!over) hear(e.data);
  });
  // One whose file couldn't be read, or wasn't allowed, says so with no words.
  worker.addEventListener('error', (e) => lost(e.message || "Preview's worker couldn't be started"));
  worker.addEventListener('messageerror', () => lost("a message of Preview's couldn't be read"));
  worker.postMessage({ type: 'core', core: coreModule() } satisfies PreviewStart);
  return { post: (m) => worker.postMessage(m), end };
};

/** In the page, on its own core. A crash there is the page's core gone too, which the page comes back from by itself (worker-host.ts viewLost). */
export const inPage: StartPreview = (hear) => {
  let over = false;
  const runner = new PreviewRunner({ calls: coreCalls, now: () => performance.now(), post: (m) => void (over || hear(m)) });
  return {
    post: (m) => runner.handle(m),
    end: () => {
      if (over) return;
      over = true;
      runner.handle({ type: 'leave' });
    },
  };
};

export const START: StartPreview = inWorker;
