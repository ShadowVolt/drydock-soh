// SPDX-License-Identifier: MIT
// The check worker on a Node thread: a CheckHost in a worker_thread, a CheckClient on the caller's side. For the
// standalone MCP server and for Electron's main process; the caller's thread is never held up by a check.
import { Worker, type MessagePort } from 'node:worker_threads';
import { CheckClient, type PortLike } from '@drydock-soh/core/api';

/** A PortLike over a worker or a message port. It tells the client when the thread exits, crashes or the port closes. */
export function nodePort(p: MessagePort | Worker): PortLike {
  return {
    postMessage: (m) => p.postMessage(m),
    listen: (fn) => {
      const on = (m: unknown): void => fn(m);
      p.on('message', on);
      return () => void p.off('message', on);
    },
    onClose: (fn) => {
      let told = false;
      const tell = (reason: string): void => {
        if (told) return;
        told = true;
        fn(reason);
      };
      // A crash comes as 'error' and then 'exit': the first reason told is the more useful one.
      const onError = (e: unknown): void => tell(`the check worker crashed: ${e instanceof Error ? e.message : String(e)}`);
      const onExit = (): void => tell('the check worker stopped');
      const onMessageError = (e: Error): void => tell(`the check worker sent a message that couldn't be read: ${e.message}`);
      if ('threadId' in p) {
        p.on('error', onError);
        p.on('exit', onExit);
      } else {
        p.on('close', onExit);
      }
      p.on('messageerror', onMessageError);
      return () => {
        p.off('error', onError);
        p.off('exit', onExit);
        p.off('close', onExit);
        p.off('messageerror', onMessageError);
      };
    },
  };
}

/**
 * Starts a worker thread holding a CheckHost and the client for it. `stop()` ends the thread and resolves when it has
 * exited; calls still waiting then reject. `worker` is the thread, for a host that wants its own handle on it.
 */
export function startCheckWorker(): { client: CheckClient; stop(): Promise<void>; worker: Worker } {
  const worker = new Worker(new URL('./check-worker-boot.mjs', import.meta.url));
  const client = new CheckClient(nodePort(worker));
  return {
    client,
    worker,
    stop: async () => {
      await worker.terminate();
    },
  };
}
