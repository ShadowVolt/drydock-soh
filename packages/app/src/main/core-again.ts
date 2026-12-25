// SPDX-License-Identifier: MIT
// Main's own core (packages/core-rs): main asks it a few things that stand alone, such as a new library's file or the
// library id in a companion just saved. It keeps nothing there between two calls. So when the core fails, only the call that
// met it is lost, and a new core takes its place with the next one.
import { onLost, restart } from '@drydock-soh/core-rs';

/** Keeps main's core running, and says in the log when it failed. Gives the call that stops it. */
export function coreAgain(log: (text: string) => void): () => void {
  return onLost((e) => {
    log(`main's core failed, and a new one takes its place: ${e.message}`);
    // Not in the middle of the call that failed, which still has to throw.
    queueMicrotask(restart);
  });
}
