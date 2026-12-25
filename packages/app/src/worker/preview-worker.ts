// SPDX-License-Identifier: MIT
// Preview's thread: a Web Worker of the page's own, started on entering and ended on leaving (renderer/preview/preview-link.ts).
// It has a core of its own, made from the module the page compiled, so it neither reads nor compiles the file. A design's page
// may start it because its rule for scripts ('self' in index.html) is the rule for workers too: it has to be a file of the
// build beside the page's own, never a blob or a data address.
import { useCoreSync } from '@drydock-soh/core-rs';
import type { PreviewAsk, PreviewSays, PreviewStart } from '../shared/preview-protocol';
import { coreCalls, PreviewRunner } from './preview-runner';

/** The worker's own global, which the page's types don't have. */
const thread = globalThis as unknown as {
  postMessage(m: PreviewSays, transfer: readonly ArrayBuffer[]): void;
  addEventListener(type: 'message', fn: (e: MessageEvent<PreviewStart | PreviewAsk>) => void): void;
};

const runner = new PreviewRunner({ calls: coreCalls, now: () => performance.now(), post: (m, transfer) => thread.postMessage(m, transfer ?? []) });
thread.addEventListener('message', ({ data }) => {
  if (data.type === 'core') useCoreSync(data.core);
  else runner.handle(data);
});
