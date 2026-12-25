// SPDX-License-Identifier: MIT
// The thread's side of the check worker: a CheckHost over the worker's parent port. Started by startCheckWorker; it
// holds no game logic, the host and the core it runs come from the curated api.
import { parentPort } from 'node:worker_threads';
import { performance } from 'node:perf_hooks';
import { CheckHost, type HostRequest } from '@drydock-soh/core/api';

if (!parentPort) throw new Error('the check worker entry runs as a worker thread');
const port = parentPort;
const host = new CheckHost({
  post: (e) => port.postMessage(e),
  schedule: (fn) => void setImmediate(fn),
  now: () => performance.now(),
});
port.on('message', (m) => host.handle(m as HostRequest));
